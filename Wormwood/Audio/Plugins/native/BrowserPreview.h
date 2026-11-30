#pragma once
#include <string>
struct Vst3UiWindow;
// Main thread only. Suppress activation while constructing a catalog editor.
bool Vst3UI_SetPreviewMode(bool enabled);
std::string Vst3UI_CapturePreview(Vst3UiWindow* window);
