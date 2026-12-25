//! Serialized control/preparation document operations for the seconds-based workstation.
//! Free-time clips remain independent; optional warped audio uses the shared
//! Cardinal musical-time map.
//! No function in this module belongs in a real-time audio callback.
// Import, edit, record and reload must agree on document capacity. The
// piano roll has a separate GPU limit per clip. Never publish uneditable
// clips, even if they would still fit in the document.
pub(crate) mod limits {
    pub const CLIPS: usize = 4096;
    pub const SOURCES: usize = 1024;
    pub const DOCUMENT_NOTES: usize = 65_536;
    pub const DOCUMENT_POINTS: usize = 65_536;
    pub const CLIP_NOTES: usize = 2048;
}
#[path="SampleGalaxy.rs"]
pub(crate) mod sample_galaxy;
#[path="SampleGalaxyAnalysis.rs"]
pub(crate) mod sample_galaxy_analysis;
#[path="Mida.rs"]
pub(crate) mod mida;
#[path="BrowserPreviews.rs"]
pub(crate) mod browser_previews;
#[path = "Automation.rs"]
mod automation;
#[path = "Automation3D.rs"]
pub(crate) mod automation_3d;
#[cfg(test)]
#[path = "BackendTests.rs"]
mod backend_tests;
#[path = "Buses.rs"]
pub(crate) mod buses;
#[path = "RecordingFile.rs"]
mod recording_file;
#[path = "Document.rs"]
mod document;
#[path="Channels.rs"]
mod channels;
#[path = "Guides.rs"]
mod guides;
#[path = "Panel.rs"]
mod panel;
#[path = "Playback.rs"]
mod playback;
#[cfg(target_os = "wasi")]
pub(crate) use playback::BrowserRange;
#[cfg(target_os = "wasi")]
pub(crate) const BROWSER_LOOKAHEAD_FRAMES: usize = 8192;
#[cfg(target_os = "wasi")]
pub(crate) const BROWSER_DEEP_LOOKAHEAD_FRAMES: usize = 16384;
#[path = "MixPreview.rs"]
pub(crate) mod mix_preview;
#[cfg(test)]
#[path = "PlaybackTests.rs"]
mod playback_tests;
#[path = "Rhythm.rs"]
mod rhythm;
#[path = "Routing.rs"]
mod routing;
#[path = "TrackIo.rs"]
pub(crate) mod track_io;
#[path = "KeyboardToggle.rs"]
pub(crate) mod keyboard_toggle;
#[path = "TrackIoScene.rs"]
pub(crate) mod track_io_scene;
#[path = "TrackInputBlock.rs"]
mod track_input_block;
#[path = "AudioPlaylistMenu.rs"]
pub(crate) mod audio_playlist_menu;
#[path = "TrackColor.rs"]
pub(crate) mod track_color;
#[path = "AudioPlaylists.rs"]
mod audio_playlists;
#[path = "CcComp.rs"]
pub(crate) mod cc_comp;
#[path = "Recording.rs"]
mod recording;
#[path = "AutomationCapture.rs"]
mod automation_capture;
#[path = "MidiCapture.rs"]
pub(crate) mod midi_capture;

pub(crate) use document::{State, SharedSnapshot, dispatch};
#[path="SharedDocument.rs"] mod shared_document;
pub(crate) use shared_document::{Owner, TransportSnapshot};

#[path = "Export.rs"]
mod export;
#[path = "ExportWave.rs"]
mod export_wave;
#[path = "ExportDialog.rs"]
pub(crate) mod export_dialog;
#[cfg(test)]
#[path = "ExportTests.rs"]
mod export_tests;

#[path = "GemMesh.rs"]
pub(crate) mod gem_mesh;
#[path = "PanelMotion.rs"]
pub(crate) mod panel_motion;

const TOUCH_LAYOUT: bool = crate::platform_profile::CURRENT.touch();
#[path = "PanelLayoutCore.rs"]
pub(crate) mod panel_layout_core;
#[path = "ReloadProtocol.rs"]
mod reload_protocol;
#[path = "UiReload.rs"]
pub(crate) mod ui_reload;

#[path = "PanelLayout.rs"]
pub(crate) mod panel_layout;

#[path = "FloorLight.rs"]
pub(crate) mod floor_light;
#[path = "RenderDefaults.rs"]
pub(crate) mod render_defaults;
#[path = "DeferredFloor.rs"]
pub(crate) mod deferred_floor;

#[path = "OrigamiControl.rs"]
pub(crate) mod origami_control;

#[path = "TransportControls.rs"]
pub(crate) mod transport_controls;
#[path = "TransportPose.rs"]
pub(crate) mod transport_pose;

#[path = "DecorativeControls.rs"]
pub(crate) mod decorative_controls;

#[path = "ControlEngraving.rs"]
pub(crate) mod control_engraving;

#[path = "InputMonitor.rs"]
pub(crate) mod input_monitor;

#[path = "EdisonDemo.rs"]
pub(crate) mod edison_demo;

#[path = "Engraving.rs"]
pub(crate) mod engraving;

#[path = "FrameCadence.rs"]
pub(crate) mod frame_cadence;
#[path = "Benchmark.rs"]
pub(crate) mod benchmark;

#[path = "PianoRoll.rs"]
pub(crate) mod piano_roll;
#[path = "PianoRollScene.rs"]
pub(crate) mod piano_roll_scene;
#[path = "BubbleNotes.rs"]
pub(crate) mod bubble_notes;

#[path = "AudioSpheres.rs"]
pub(crate) mod audio_spheres;
#[path = "SourceAnalysis.rs"]
mod source_analysis;
#[cfg(test)]
#[path = "SourceAnalysisTests.rs"]
mod source_analysis_tests;
#[path = "SpatialMix.rs"]
pub(crate) mod spatial_mix;
#[path = "SphereDiagnostic.rs"]
pub(crate) mod sphere_diagnostic;

#[path = "Arrangement.rs"]
pub(crate) mod arrangement;
#[path = "Browser.rs"]
pub(crate) mod browser;
#[path = "TimelineScene.rs"]
pub(crate) mod timeline_scene;

#[path = "PluginRender.rs"]
mod plugin_render;

#[path = "PluginInserts.rs"]
pub(crate) mod plugin_inserts;

#[path = "CardinalTheme.rs"]
pub(crate) mod cardinal_theme;

#[path = "UserStyle.rs"]
pub(crate) mod user_style;
#[path = "StyleShader.rs"]
pub(crate) mod style_shader;
#[path = "ShaderSpecialization.rs"]
pub(crate) mod shader_specialization;

#[path = "RubyResponsePlan.rs"]
pub(crate) mod ruby_response_plan;
#[path = "RubyResolveReuse.rs"]
pub(crate) mod ruby_resolve_reuse;
#[path = "RubyResponseShader.rs"]
pub(crate) mod ruby_response_shader;

#[path = "TimelineBars.rs"]
pub(crate) mod timeline_bars;
#[path = "PluginBrowser.rs"]
pub(crate) mod plugin_browser;
#[path = "PluginSurface.rs"]
pub(crate) mod plugin_surface;
#[path = "StockEq.rs"]
pub(crate) mod stock_eq;
#[path = "StockVuMeter.rs"]
pub(crate) mod stock_vu_meter;
#[path = "StockTuner.rs"]
pub(crate) mod stock_tuner;
#[path = "StockBalancePan.rs"]
pub(crate) mod stock_balance_pan;
#[path="TimelineEdits.rs"]
mod timeline_edits;
#[path = "SidechainRouting.rs"]
pub(crate) mod sidechain_routing;
#[path = "StockSidechain.rs"]
pub(crate) mod stock_sidechain;
#[path = "BottomPanel.rs"]
pub(crate) mod bottom_panel;
#[path = "LoopbackHistory.rs"]
pub(crate) mod loopback_history;
#[path = "SpectralRepair.rs"]
pub(crate) mod spectral_repair;
#[path = "ClipTreatment.rs"]
mod clip_treatment;

#[path = "BottomPanelAdapter.rs"]
pub(crate) mod bottom_panel_adapter;

#[path = "RetrospectiveRecall.rs"]
pub(crate) mod retrospective_recall;

#[cfg(test)]
#[path = "BottomPanelBackendTests.rs"]
mod bottom_panel_backend_tests;

#[path = "BottomPanelRuntime.rs"]
pub(crate) mod bottom_panel_runtime;

// Alpha hides audio warp editing. Existing maps still render and round-trip.
pub(crate) const WARP_EDITOR_ENABLED: bool = false;

#[path = "WarpDsp.rs"]
pub(crate) mod warp_dsp;
#[path = "WarpGrid.rs"] pub(crate) mod warp_grid;
#[path = "WarpMap.rs"]
pub(crate) mod warp_map;

#[path = "WarpTreatment.rs"]
mod warp_treatment;
pub(crate) use warp_treatment::Clock as WarpClock;

#[path="MixerMeters.rs"]
mod mixer_meters;

#[path="LoopControl.rs"] pub(crate) mod loop_control;
#[path="TimelineBarScene.rs"] pub(crate) mod timeline_bar_scene;

#[path="MusicalTime.rs"] pub(crate) mod musical_time;

#[path="ChoiceMenu.rs"] pub(crate) mod choice_menu;
#[path="Varispeed.rs"] pub(crate) mod varispeed;
#[path="RenderClock.rs"] pub(crate) mod render_clock;
#[path="DelayCompensation.rs"] pub(crate) mod delay_compensation;

#[path = "StockEqGems.rs"]
pub(crate) mod stock_eq_gems;


#[path="WarpTiming.rs"] mod warp_timing;
#[cfg(test)] #[path="WarpTimingTests.rs"] mod warp_timing_tests;

#[path="BottomPanelScene.rs"] pub(crate) mod bottom_panel_scene;

#[path="FaderComponents.rs"] pub(crate) mod fader_components;

#[cfg(test)]
#[path = "MidiCaptureIntegrationTests.rs"]
mod midi_capture_integration_tests;

#[path="CaptureTimeline.rs"] pub(crate) mod capture_timeline;


#[path="MidiKeyboard.rs"] pub(crate) mod midi_keyboard;
#[path = "CcAutomation.rs"]
pub(crate) mod cc_automation;
#[path = "CcParameterPicker.rs"]
pub(crate) mod cc_parameter_picker;



#[path="RetrospectiveBuffer.rs"] pub(crate) mod retrospective_buffer;
#[path="CaptureListeners.rs"] pub(crate) mod capture_listeners;
#[path="RetrospectiveInsert.rs"] mod retrospective_insert;
#[path="RetrospectiveRuntime.rs"] pub(crate) mod retrospective_runtime;

#[path="LivePanelData.rs"] pub(crate) mod live_panel_data;

#[path="BottomOverlay.rs"] pub(crate) mod bottom_overlay;
#[path="SourceTransients.rs"] mod source_transients;

#[path = "Lightbox.rs"]
pub(crate) mod lightbox;
#[path = "Settings.rs"]
pub(crate) mod settings;

#[path="CameraBackdrop.rs"]
pub(crate) mod camera_backdrop;

#[cfg(test)]
#[path = "SignalIntegrityTests.rs"]
mod signal_integrity_tests;

#[path="MobileWorkstationInput.rs"]
pub(crate) mod mobile_workstation_input;

#[path = "RainbowWaveform.rs"]
pub(crate) mod rainbow_waveform;
#[path = "FftWaveform.rs"]
pub(crate) mod fft_waveform;
#[path="AmplitudeRgb.rs"]
pub(crate) mod amplitude_rgb;

#[path="PianoWorkspace.rs"] pub(crate) mod piano_workspace;
#[path="RhythmPerformance.rs"] pub(crate) mod rhythm_performance;

#[path="DrumRack.rs"] pub(crate) mod drum_rack;
#[path="DrumRackUi.rs"] pub(crate) mod drum_rack_ui;
#[path="DrumSample.rs"] mod drum_sample;

#[path="PianoTuning.rs"] pub(crate) mod piano_tuning;
#[path="PianoScene.rs"] pub(crate) mod piano_scene;

#[path="PianoKeyLayout.rs"] pub(crate) mod piano_key_layout;

#[path = "AudioLibrary.rs"]
pub(crate) mod audio_library;

#[path="PausedWorld.rs"] pub(crate) mod paused_world;

#[path = "Tutorial.rs"]
pub(crate) mod tutorial;

#[path="ClipFades.rs"] pub(crate) mod clip_fades;

#[path="TrackFreeze.rs"] pub(crate) mod track_freeze;

#[path = "Undo.rs"]
mod undo;

#[path="StageLighting.rs"]
pub(crate) mod stage_lighting;

#[path="NoteBend.rs"] pub(crate) mod note_bend;

#[path="ComputerScreen.rs"]
pub(crate) mod computer_screen;

#[path="TimelineControls.rs"]
pub(crate) mod timeline_controls;

#[path="Viewports.rs"] pub(crate) mod viewports;

#[path="AudioPreview.rs"] pub(crate) mod audio_preview;

#[path = "MidiFile.rs"] pub(crate) mod midi_file;
#[path = "AudioImport.rs"]
pub(crate) mod audio_import;

#[path = "PluginImport.rs"]
mod plugin_import;

#[cfg(test)]
#[path="CcModTests.rs"]
mod cc_mod_tests;

#[path="RoutingRack.rs"]
pub(crate) mod routing_rack;

#[path="FilePicker.rs"] pub(crate) mod file_picker;

#[path="SampleRate.rs"]
mod sample_rate;
#[path="RateImport.rs"]
pub(crate) mod rate_import;

#[path="Project.rs"] pub(crate) mod project;

#[path="RemoteControl.rs"]
pub(crate) mod remote_control;

#[path="HostAudio.rs"]
pub(crate) mod host_audio;
#[cfg(unix)]
#[path="SessionHistory.rs"]
pub(crate) mod session_history;
#[cfg(target_os="macos")]
#[path="SessionRelay.rs"]
pub(crate) mod session_relay;

#[path="RemotePlugin.rs"]
pub(crate) mod remote_plugin;

#[path = "ColorDistortion.rs"]
pub(crate) mod color_distortion;

#[path = "Navigation.rs"]
pub(crate) mod navigation;

#[path = "ClipOverview.rs"]
pub(crate) mod clip_overview;

#[path = "Onboarding.rs"]
pub(crate) mod onboarding;
#[path = "AppearancePreview.rs"]
pub(crate) mod appearance_preview;
#[path="AudioSettings.rs"]
pub(crate) mod audio_settings;
#[path="ThemePicker.rs"]
pub(crate) mod theme_picker;

#[path="Background.rs"]
pub(crate) mod background;

#[path="KeyboardPopout.rs"] pub(crate) mod keyboard_popout;

#[path="SoundSetup.rs"]
pub(crate) mod sound_setup;

#[path="PianoAppearance.rs"]
pub(crate) mod piano_appearance;

#[path = "TrackHandles.rs"]
pub(crate) mod track_handles;

#[path="PanelPages.rs"]
pub(crate) mod panel_pages;

#[path="OnboardingStage.rs"]
pub(crate) mod onboarding_stage;
#[path = "Localization.rs"]
pub(crate) mod localization;

#[path="Controls.rs"] pub(crate) mod controls;

#[path="AutomationWorkspace.rs"]
pub(crate) mod automation_workspace;

#[path="ThemeStudio.rs"]
pub(crate) mod theme_studio;

#[path="OnboardingAudio.rs"]
pub(crate) mod onboarding_audio;

#[path="PluginDiscovery.rs"]
pub(crate) mod plugin_discovery;

#[path="MeterTrack.rs"]
pub(crate) mod meter_track;

#[path="PadSampleEditor.rs"] pub(crate) mod pad_sample_editor;

#[path="ClipEditing.rs"] pub(crate) mod clip_editing;

// Temporary release cut. Keep project masks round-trippable and leave
// independent waveform colouring, mixer meters and warp analysis alone.
pub(crate) const SPECTRAL_EDITING: bool = false;
#[path="Pcm.rs"] pub(crate) mod pcm;

#[path = "Metronome.rs"]
pub(crate) mod metronome;
#[path="ExternalMidi.rs"] pub(crate) mod external_midi;
