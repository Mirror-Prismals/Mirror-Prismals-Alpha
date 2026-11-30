# Third-party components

The top-level Apache-2.0 license applies to project-authored material only.
Dependencies retain their own licenses. Cargo.lock pins the dependency revisions.

- NIH-plug: ISC. https://github.com/robbert-vdh/nih-plug
- vst3-sys, used by the VST3 wrapper: GPLv3 at the pinned revision.
  https://github.com/RustAudio/vst3-sys
  NIH-plug's README explicitly discusses GPLv3 compliance for VST3 builds.
- Vendored egui-baseview: MIT. Its LICENSE and LOCAL-PATCH.md are retained in
  vendor/egui-baseview. The patch avoids needless per-frame surface recreation.
- Other Cargo dependencies retain the licenses in their package metadata and sources.

This is a source-only package, not a completed binary-distribution notices bundle.
Before distributing binaries, include applicable dependency notices and provide
corresponding source for the GPL-covered combined build. Apache-2.0 on our own
code does not remove obligations from the VST3 bindings.

The independent crates/ifs-dsp crate has no third-party dependencies.
