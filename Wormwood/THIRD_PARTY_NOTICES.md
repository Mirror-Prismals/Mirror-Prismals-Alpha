# Third-party notices

Mirror's current product distribution is intended to be proprietary and does
not include source access. This notice and package metadata do not revoke any
license grant already made for earlier copies. The root `LICENSE` file retains
the historical Apache-2.0 text; it is not a new blanket grant over current
product releases. Third-party components retain their own licenses.

## Engraved panel font

The SSLE glyph data and packed Blender font use Cardinal's Alegreya Sans Regular,
Copyright (c) 2013 Juan Pablo del Peral (Huerta Tipografica), under the
[SIL Open Font License 1.1](BuildSupport/Licenses/AlegreyaSans-OFL.txt).
The original font is preserved; the separately named SSLE occupancy packet is
generated from its outlines. The glyph data retains the font's OFL license.

## JACK client and packaged server

Wormwood's application code uses the dynamically loaded JACK client library,
`libjack` (LGPL-2.1-or-later), and communicates with a separate JACK server.
The macOS packaging script also bundles JACK2 server components: `jackd`,
`libjackserver`, and the CoreAudio driver. Those server components have GPL
obligations separate from the client-library obligations. The older statement
that the packaged application contains no JACK binaries was incorrect.

The [LGPL 2.1 text](BuildSupport/Licenses/LGPL-2.1.txt) is included. Applicable
rights to modify the library and reverse engineer the application for debugging
those library modifications must be preserved. Future generated launchers respect
an existing `WORMWOOD_JACK_LIBRARY` setting rather than always overriding it.
The distribution check rebuilds and loads the matching sound-file library; JACK overrides are preserved by the runtime wrapper.

The Mac distribution bundles a source-built JACK2 without Berkeley DB or
libsamplerate. Matching JACK and Aften source archives, the Aften Homebrew patch,
rebuild commands and license texts are included under Resources/RuntimeSources.
Earlier package findings are recorded in
[the concrete bundle audit](BuildSupport/Licenses/JACK-BUNDLE-AUDIT.md). Do not
interpret JACK's client-library license as covering every bundled binary.

JACK is copyrighted by its upstream contributors. Version/build evidence is in
our runtime manifest; upstream source and notices are at
https://github.com/jackaudio/jack2/tree/v1.9.22.

## Rust libraries used by the current macOS build

| Component | Version | Selected license text |
| --- | --- | --- |
| serde_json | 1.0.145 | [MIT](BuildSupport/Licenses/serde_json-1.0.145-MIT.txt) |
| serde_core | 1.0.229 | [MIT](BuildSupport/Licenses/serde_core-1.0.229-MIT.txt) |
| itoa | 1.0.18 | [MIT](BuildSupport/Licenses/itoa-1.0.18-MIT.txt) |
| memchr | 2.8.3 | [MIT](BuildSupport/Licenses/memchr-2.8.3-MIT.txt) |
| ryu | 1.0.23 | [Apache-2.0](BuildSupport/Licenses/ryu-1.0.23-Apache-2.0.txt) |
| libloading | 0.8.9 | [ISC](BuildSupport/Licenses/libloading-0.8.9-ISC.txt) |
| cfg-if | 1.0.5 | [MIT](BuildSupport/Licenses/cfg-if-1.0.5-MIT.txt) |

This list describes the current build, not every optional/target-specific entry
in Cargo.lock. Update it when enabling new targets/features or changing libraries.

## Native graphics interfaces and build tool

Development builds can load installed GLFW (zlib license), Vulkan loader
(primarily Apache-2.0), and wgpu-native (MIT OR Apache-2.0) libraries. The
self-contained macOS runtime packager bundles GLFW and wgpu-native. Its exact
closure, notices and pre-signing hashes are recorded under
`Contents/Resources/RuntimeLicenses`; do not assume development and packaged
builds contain the same binaries. The generated Vulkan interfaces use
headers attributed to The Khronos Group Inc., 2015–2026 (Apache-2.0 OR MIT).
WebGPU header attribution is WebGPU-Native developers, 2019–2023 (BSD-3-Clause).
Build-time bindgen 0.72.1 is BSD-3-Clause and is not linked into the engine.

Included texts:
- [GLFW](BuildSupport/Licenses/glfw-3.4-zlib.txt)
- [wgpu-native](BuildSupport/Licenses/wgpu-native-MIT.txt)
- [WebGPU headers](BuildSupport/Licenses/webgpu-headers-BSD-3-Clause.txt)
- [bindgen](BuildSupport/Licenses/bindgen-0.72.1-BSD-3-Clause.txt)
- [Apache-2.0](LICENSE)

Native API declarations are generated from installed headers at build time;
they are not copied engine implementations. This section records those
interfaces and tools and does not imply that all build-tool transitive packages
are part of a runtime distribution.

## iOS graphics packaging

The iOS device target links the official wgpu-native 27.0.4.0 static library
(MIT OR Apache-2.0) and MoltenVK 1.4.2 static library (Apache-2.0). The pinned
archives and recorded SDK hashes remain in local output/ios-sdk. The iOS target
uses Apple's system frameworks for native surfaces and audio; it does not bundle
or link a JACK server or libjack. Preserve upstream notices from the SDK archives
along with this notice when preparing a distributable application.

## Native contact client

Physics/OGC retains the author's standalone OGC adaptation and its attribution
to Anka He Chen's Apache-2.0 Gaia implementation (revision c229692). See
Physics/OGC/PROVENANCE.json for the preserved source hashes and subsequent
wrapper changes. This does not establish equivalence to the SIGGRAPH solver.
GLM 1.0.2 headers are compiled into this client; their notice is retained in
[glm-1.0.2.txt](BuildSupport/Licenses/glm-1.0.2.txt). The client uses the system
C++ runtime. This contact client does not itself link the JACK server.

The macOS component-drag cursor label also bundles the unchanged Cardinal
Alegreya Sans Regular font at Procedures/Fonts/AlegreyaSans-Regular.ttf under
the same SIL OFL 1.1 notice above; it is not installed as a system font.

The macOS plugin catalog uses the unchanged Cardinal Material Icons Round font
at Procedures/MaterialDesign/MaterialIconsRound-Regular.otf. Its Apache-2.0
notice is retained in Procedures/MaterialDesign/LICENSE.txt. The font is loaded
from the application resources and is not installed as a system font.


## ChucK audio engine and embedded sound-file code

The vendored ChucK engine identifies itself as 1.5.5.8 (chai). Upstream offers
MIT and GPL alternatives; both provided license texts are preserved in the
macOS app under `EngineAssets/ThirdPartyLicenses/ChucK`, with a fingerprint of
the exact local sources. Mirror selects the upstream MIT alternative for ChucK's own code; older
helper headers remain preserved unchanged. This selection does not extend to
the separately licensed libsndfile/GSM code or change Mirror's own license.

`Audio/native/chuck/util_sndfile.c` embeds libsndfile with LGPL-2.1-or-later
notices and GSM code attributed to Jutta Degener and Carsten Bormann. The
packagers stage component-specific notices under `licenses` for the browser
and `EngineAssets/ThirdPartyLicenses/libsndfile` for macOS. On macOS this exact
implementation is a separate replaceable `libmirror_sndfile.dylib`; its matching
source and rebuild/replacement instructions are in `Resources/RuntimeSources/libsndfile`.
Other platforms retain separate distribution-review requirements.

## Additional packaged macOS runtime components

The public Mac package uses JACK2 1.9.22 built with optional Berkeley DB and
libsamplerate support disabled. Its CoreAudio driver uses Aften 0.0.8
(LGPL-2.1-or-later). Matching Aften source, the installed Homebrew recipe/patch,
and rebuild instructions accompany the app. The old Homebrew JACK dependency
closure is not used in this package. Runtime inventories preserve notices and
binary hashes; they are engineering evidence, not a legal opinion.


## Opus streaming codec

The optional desktop streaming helper dynamically loads libopus. The macOS
runtime bundle includes the installed libopus 1.6.1 build, its BSD-style COPYING
notice, and the associated package evidence under `RuntimeLicenses/opus`. The
codec changes streamed audio only; it does not change ownership or licenses of
user recordings. Distribution of this codec does not grant rights over Mirror's
own source.

## Kenney Cursor Pack 1.1

The cursor images in `Art/AudioWorkstation/Cursors/basic` and `outline` are by
Kenney (www.kenney.nl), licensed under Creative Commons Zero (CC0).
The original license is included in that asset directory.

## Audio session encoding

Mirror uses base64 0.22.1 under the following license.

The MIT License (MIT)

Copyright (c) 2015 Alice Maz

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.

## Water sampling workers

### rayon-core-1.13.0

Copyright (c) 2010 The Rust Project Developers

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

### crossbeam-deque-0.8.8

The MIT License (MIT)

Copyright (c) 2019 The Crossbeam Project Developers

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

### crossbeam-epoch-0.9.21

The MIT License (MIT)

Copyright (c) 2019 The Crossbeam Project Developers

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
