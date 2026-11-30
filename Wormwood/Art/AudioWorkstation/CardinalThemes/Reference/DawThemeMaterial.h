#pragma once
#include <string>

namespace DawThemeMaterial {
inline std::string Key(int kind, const std::string& id) {
    return kind == 1 || id.rfind("bottom_nav_", 0) == 0 ? "button:" + id : id;
}

template <typename Daw>
bool IsGem(const Daw& daw, int kind, const std::string& id) {
    const auto starts = [&](const char* prefix) { return id.rfind(prefix, 0) == 0; };
    if (daw.activeThemeGemPanels && (kind == 0 || (kind == 3 && starts("panel_left_")))) return true;
    if (daw.activeThemeGemButtons && (kind == 1 || (kind == 3 && starts("bottom_nav_")))) return true;
    return kind == 3 && (
        (daw.activeThemeGemTimeline && (id == "timeline_loop" || id == "timeline_zoom"))
        || (daw.activeThemeBackdropMode == "gem" && id == "plain_background")
        || (daw.activeThemeGemFaders && (starts("fader_housing:") || starts("fader_knob:")))
        || (daw.activeThemeGemTrackHandles && starts("track_handle:"))
        || (daw.activeThemeGemShapingEq && starts("stock_eq:"))
        || (daw.activeThemeGemChannelRack && starts("channel_rack_")));
}
} // namespace DawThemeMaterial
