use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=Render/WorkstationCcParameterPicker.m");
    println!("cargo:rerun-if-changed=Render/CcStbEasyFont.h");
    println!("cargo:rerun-if-changed=Audio/Plugins/native/AutomationParameters.h");
    let ios = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios");
    let browser = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Assemble the shared material tail at build time, preserving walnut bytes.
    let mut scene_materials=Vec::new();
    for path in ["Procedures/Assets/Theatre/table_material.rgba", "Procedures/Assets/Terrain/rock_materials.rgba", "Procedures/Assets/Terrain/grass_material.rgba", "Procedures/Assets/Terrain/dirt_material.rgba", "Procedures/Assets/Theatre/exterior_material.rgba", "Procedures/Assets/Theatre/carpet_material.rgba", "Procedures/Assets/Materials/object_surfaces.rgba"] {
        println!("cargo:rerun-if-changed={path}");
        scene_materials.extend(std::fs::read(path).expect("scene material bake is required"));
    }
    assert_eq!(scene_materials.len(),22_369_680);
    // Empty slots only: selected mods supply these pixels at runtime.
    scene_materials.resize(scene_materials.len()+8*1_398_100,0);
    std::fs::write(out.join("scene_materials.rgba"),scene_materials).expect("write shared material tail");

    // Browser builds consume WGSL directly and never bind native GPU libraries.
    if browser {
        // Never accidentally consume generated native bindings from another
        // target or an earlier diagnostic probe.
        for name in ["vk.rs","wgpu.rs"] {
            let path=out.join(name);
            if path.exists(){std::fs::remove_file(path).expect("remove native browser binding");}
        }
        return;
    }

    if cfg!(target_os = "macos") && env::var_os("LIBCLANG_PATH").is_none() {
        // build.rs is single-threaded here, before loading libclang.
        unsafe {
            env::set_var(
                "LIBCLANG_PATH",
                "/Library/Developer/CommandLineTools/usr/lib",
            );
        }
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("macos") {
        println!("cargo:rerun-if-changed=Render/MaterialHUD.m");
        println!("cargo:rerun-if-changed=Render/PauseMenu.m");
        println!("cargo:rerun-if-changed=Render/WorkstationAccessPreferences.h");
        println!("cargo:rustc-link-search=native=/opt/homebrew/lib");
        for library in ["opusfile", "opus", "ogg"] { println!("cargo:rustc-link-lib=static={library}"); }
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=CoreVideo");
        let object=out.join("material-hud.o");let archive=out.join("libmirror_material_hud.a");
        let pause_object=out.join("pause-menu.o");
        let front_menu_object=out.join("front-menu.o");
        let mod_trust_object=out.join("mod-trust.o");
        let title_music_object=out.join("title-music.o");
        for path in ["Platform/ModTrust.m", "Render/FrontMenu.m", "Render/TitleMusic.m", "BuildSupport/macOS/MenuRenderer.h"] { println!("cargo:rerun-if-changed={path}"); }
        for framework in ["OpenGL", "Metal"] { println!("cargo:rustc-link-lib=framework={framework}"); }
        let sync_object=out.join("local-project-sync.o");
        println!("cargo:rerun-if-changed=Platform/LocalProjectSync.h");
        println!("cargo:rerun-if-changed=Platform/LocalProjectSync.m");
        println!("cargo:rustc-link-lib=framework=Network");
        println!("cargo:rustc-link-lib=framework=Security");
        let display_object=out.join("display-cadence.o");
        let aggregate_object=out.join("mac-audio-aggregate.o");
        let desktop_object=out.join("desktop-audio.o");
        println!("cargo:rerun-if-changed=Platform/DesktopAudio.m");
        println!("cargo:rustc-link-lib=framework=ScreenCaptureKit");
        let background_object=out.join("background-video.o");println!("cargo:rerun-if-changed=Render/BackgroundVideo.m");
        println!("cargo:rerun-if-changed=BaseSystem/LayerOne/MacAudioAggregate.m");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
        let controls_object=out.join("workstation-controls.o");
        println!("cargo:rerun-if-changed=Render/WorkstationControls.m");
        println!("cargo:rerun-if-changed=Render/WorkstationCursor.m");
        println!("cargo:rerun-if-changed=Render/WorkstationPluginSurface.m");
        println!("cargo:rerun-if-changed=Render/WorkstationAccessibility.m");
        println!("cargo:rerun-if-changed=Render/PauseInput.h");
        println!("cargo:rerun-if-changed=Render/DisplayCadence.m");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=CoreText");
        println!("cargo:rerun-if-changed=Workstation/ExportDialog.m");
        println!("cargo:rerun-if-changed=Workstation/AudioImportDialog.m");
        let export_object=out.join("workstation-export-dialog.o");
        let arch=if env::var("CARGO_CFG_TARGET_ARCH").as_deref()==Ok("aarch64"){"arm64"}else{"x86_64"};
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Render/MaterialHUD.m","-o"]).arg(&object).status().expect("compile material HUD").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-I/opt/homebrew/include","-I/opt/homebrew/include/opus","-c","Render/PauseMenu.m","-o"]).arg(&pause_object).status().expect("compile pause menu").success());
        for (source,object) in [("Platform/ModTrust.m",&mod_trust_object),("Render/FrontMenu.m",&front_menu_object),("Render/TitleMusic.m",&title_music_object)] {
            assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-Wno-deprecated-declarations","-mmacosx-version-min=13.0","-I/opt/homebrew/include","-I/opt/homebrew/include/opus","-c",source,"-o"]).arg(object).status().expect("compile graphical menu").success());
        }
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Platform/LocalProjectSync.m","-o"]).arg(&sync_object).status().expect("compile local project sync").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Workstation/ExportDialog.m","-o"]).arg(&export_object).status().expect("compile workstation export dialog").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Render/DisplayCadence.m","-o"]).arg(&display_object).status().expect("compile display metadata reader").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Render/WorkstationControls.m","-o"]).arg(&controls_object).status().expect("compile workstation controls").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","BaseSystem/LayerOne/MacAudioAggregate.m","-o"]).arg(&aggregate_object).status().expect("compile CoreAudio duplex setup").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Render/BackgroundVideo.m","-o"]).arg(&background_object).status().expect("compile background video decoder").success());
        assert!(Command::new("xcrun").args(["clang","-arch",arch,"-fobjc-arc","-mmacosx-version-min=13.0","-c","Platform/DesktopAudio.m","-o"]).arg(&desktop_object).status().expect("compile desktop capture").success());
        assert!(Command::new("xcrun").args(["ar","rcs"]).arg(&archive).arg(&object).arg(&pause_object).arg(&front_menu_object).arg(&mod_trust_object).arg(&title_music_object).arg(&sync_object).arg(&export_object).arg(&display_object).arg(&controls_object).arg(&aggregate_object).arg(&desktop_object).arg(&background_object).status().expect("archive native game UI").success());
        println!("cargo:rustc-link-search=native={}",out.display());println!("cargo:rustc-link-lib=static=mirror_material_hud");println!("cargo:rustc-link-lib=framework=Cocoa");
    }
// Native VST3/CLAP/AU/VST2 hosting is desktop-only; no SDK/compiler/link
// dependency from this subtree participates in an iOS build.
if env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("macos") {
    println!("cargo:rerun-if-changed=Audio/Plugins");
    let native=out.join("plugin-native");
    let arch=if env::var("CARGO_CFG_TARGET_ARCH").as_deref()==Ok("aarch64"){"arm64"}else{"x86_64"};
    assert!(Command::new("cmake").args(["-S","Audio/Plugins","-B"]).arg(&native)
        .args(["-G","Unix Makefiles","-DCMAKE_BUILD_TYPE=Release","-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0"])
        .arg(format!("-DCMAKE_OSX_ARCHITECTURES={arch}")).status().expect("configure plugin host").success());
    assert!(Command::new("cmake").arg("--build").arg(&native).args(["--parallel","4"])
        .status().expect("compile plugin host").success());
    println!("cargo:rustc-link-search=native={}",native.display());
    println!("cargo:rustc-link-lib=static=wormwood_plugins");
    for framework in ["Cocoa","AudioToolbox","AudioUnit","CoreFoundation","QuartzCore"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
    // A Windows x64 build can use the same MinGW toolchain prefix as
    // BuildSupport/Windows/build_vst2_worker.py from a non-Windows host.
    // Keep host tools (libclang, Python, shader compiler) separate from
    // target tools and headers (MinGW, windres, ChucK and stock inserts).
    let cross_windows = env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu")
        && !env::var("HOST").unwrap().contains("-windows-");
    let prefix = env::var("WORMWOOD_NATIVE_PREFIX").unwrap_or_else(|_| "/opt/homebrew".into());
    println!("cargo:rerun-if-env-changed=WORMWOOD_NATIVE_PREFIX");
    println!("cargo:rerun-if-env-changed=LIBCLANG_PATH");
    println!("cargo:rerun-if-env-changed=WORMWOOD_WEBGPU_INCLUDE");
    println!("cargo:rerun-if-env-changed=WORMWOOD_GLSLANG");
    for (name, header, source) in [
        ("vk", "vulkan/vulkan.h", "Render/vulkan.rs"),
        ("wgpu", "wgpu.h", "Render/webgpu.rs"),
    ] {
        println!("cargo:rerun-if-changed={source}");
        let helper = if name == "vk" { "Render/Water/vulkan.rs" } else { "Render/Water/webgpu.rs" };
        println!("cargo:rerun-if-changed={helper}");
        let plants=if name=="vk"{"Render/Vegetation/vulkan.rs"}else{"Render/Vegetation/webgpu.rs"};
        println!("cargo:rerun-if-changed={plants}");
        let mut code = format!("{}\n{}\n{}", std::fs::read_to_string(source).unwrap(), std::fs::read_to_string(helper).unwrap(), std::fs::read_to_string(plants).unwrap());
        if name == "wgpu" {
            println!("cargo:rerun-if-changed=Render/MonitorTransfer.rs");
            code.push_str(&std::fs::read_to_string("Render/MonitorTransfer.rs").unwrap());
            println!("cargo:rerun-if-changed=Render/DesktopOverlay.rs");
            code.push_str(&std::fs::read_to_string("Render/DesktopOverlay.rs").unwrap());
        }
        let function_prefix = if name == "vk" { "vk" } else { "wgpu" };
        let symbols: std::collections::BTreeSet<String> = code
            .split('.')
            .filter(|piece| piece.starts_with(function_prefix))
            .map(|piece| {
                piece
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect()
            })
            .collect();
        let pattern = format!("^({})$", symbols.into_iter().collect::<Vec<_>>().join("|"));
        let input = if name == "wgpu" {
            env::var_os("WORMWOOD_WEBGPU_INCLUDE")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(&prefix).join("include"))
                .join(header)
        } else {
            PathBuf::from(&prefix).join("include").join(header)
        };
        println!("cargo:rerun-if-changed={}", input.display());
        let mut builder = bindgen::Builder::default().header(input.to_str().unwrap());
        if cross_windows {
            let gcc = Command::new("x86_64-w64-mingw32-gcc").arg("-print-sysroot")
                .output().expect("MinGW cross compiler required");
            assert!(gcc.status.success(), "cannot locate MinGW headers");
            let root = String::from_utf8(gcc.stdout).unwrap();
            builder = builder.clang_arg("--target=x86_64-w64-mingw32");
            if !root.trim().is_empty() {
                builder = builder.clang_arg(format!("--sysroot={}",root.trim()))
                    .clang_arg(format!("-isystem{}/x86_64-w64-mingw32/include",root.trim()));
            }
        } else if cfg!(target_os = "macos") {
            let sdk = Command::new("xcrun")
                .args([
                    "--sdk",
                    if ios { "iphoneos" } else { "macosx" },
                    "--show-sdk-path",
                ])
                .output()
                .expect("macOS SDK required");
            assert!(sdk.status.success(), "cannot locate macOS SDK");
            builder = builder
                .clang_arg("-isysroot")
                .clang_arg(String::from_utf8(sdk.stdout).unwrap().trim());
        }
        if ios {
            builder = builder
                .clang_arg("-target")
                .clang_arg("arm64-apple-ios16.0")
                .clang_arg("-DVK_USE_PLATFORM_METAL_EXT");
        }
        builder
            .clang_arg(format!("-I{prefix}/include"))
            .allowlist_function(&pattern)
            .allowlist_var(if name == "vk" { "VK_.*" } else { "WGPU.*" })
            .allowlist_type(if name == "vk" {
                "^(Vk.*FlagBits.*|PFN_vkGetInstanceProcAddr)$"
            } else {
                "^WGPU(NativeFeature|NativeSType|SurfaceSourceMetalLayer|SurfaceSourceWindowsHWND|SurfaceSourceXlibWindow|SurfaceSourceWaylandSurface|SurfaceConfigurationExtras|ShaderSourceWGSL)$"
            })
            .derive_default(true)
            .layout_tests(false)
            .generate_comments(false)
            .prepend_enum_name(false)
            .dynamic_library_name("Api")
            .dynamic_link_require_all(true)
            .generate()
            .expect("native API headers must be available")
            .write_to_file(out.join(format!("{name}.rs")))
            .unwrap();
    }
    // The workshop/contact client is independent of audio and graphics callbacks.
    if matches!(env::var("CARGO_CFG_TARGET_OS").as_deref(),Ok("macos"|"ios")) {
        let mut objects = Vec::new();
        for name in ["OffsetGeometricContact.cpp", "Bridge.cpp"] {
            let source = PathBuf::from("Physics/OGC").join(name);
            println!("cargo:rerun-if-changed={}", source.display());
            let object = out.join(format!("{name}.o"));
            let mut compiler=Command::new("xcrun");
            if ios {compiler.args(["--sdk","iphoneos","clang++","-target","arm64-apple-ios16.0"]);}else{compiler.arg("clang++");}
            let status = compiler
                .args([
                    "-std=c++17",
                    "-O2",
                    "-fPIC",
                    "-IPhysics/OGC",
                    "-c",
                ])
                .arg(format!("-I{prefix}/include"))
                .arg(&source)
                .arg("-o")
                .arg(&object)
                .status()
                .expect("C++ compiler required for OGC");
            assert!(status.success(), "OGC compilation failed");
            objects.push(object);
        }
        println!("cargo:rerun-if-changed=Physics/OGC/OffsetGeometricContact.h");
        let archive = out.join("libwormwood_ogc.a");
        let status = Command::new("xcrun")
            .args(["ar", "rcs"])
            .arg(&archive)
            .args(&objects)
            .status()
            .expect("archiver required");
        assert!(status.success());
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=wormwood_ogc");
        println!("cargo:rustc-link-lib=c++");
    }
    // Build the already-vendored embedded VM with the target platform toolchain.
    // No network access, package installation or external audio service is involved.
    if matches!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios" | "linux" | "windows")) {
        println!("cargo:rerun-if-changed=Audio/native");
        println!("cargo:rerun-if-changed=Audio/Plugins/native");
        let native = out.join("chuck-native");
        let mut configure = Command::new("cmake");
        let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
        let generator = if windows { "Ninja" } else { "Unix Makefiles" };
        configure.args(["-S", "Audio/native", "-B"]).arg(&native)
            .args(["-G", generator, "-DCMAKE_BUILD_TYPE=Release"]);
        if windows {
            println!("cargo:rerun-if-changed=Art/AppIcon/Windows");
            println!("cargo:rerun-if-changed=BuildSupport/Windows/app_icon.py");
            let mut icon = Command::new(if cross_windows { "python3" } else { "python" });
            icon.arg("BuildSupport/Windows/app_icon.py").arg(&out);
            if cross_windows { icon.arg("x86_64-w64-mingw32-windres"); }
            let icon = icon.status().expect("Windows icon build requires Python and windres");
            assert!(icon.success(), "Could not build the Mirror app icon");
            println!("cargo:rustc-link-arg-bin=wormwood={}", out.join("MirrorIcon.o").display());
            if cross_windows {
                configure.args(["-DCMAKE_SYSTEM_NAME=Windows", "-DCMAKE_SYSTEM_PROCESSOR=x86_64",
                    "-DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc", "-DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++",
                    "-DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres"]);
            } else {
                configure.args(["-DCMAKE_C_COMPILER=gcc", "-DCMAKE_CXX_COMPILER=g++"]);
            }
        }
        if matches!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios")) {
            let arch = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") { "arm64" } else { "x86_64" };
            configure.arg(format!("-DCMAKE_OSX_ARCHITECTURES={arch}"));
        }
        if ios {
            configure.args(["-DCMAKE_SYSTEM_NAME=iOS", "-DCMAKE_OSX_SYSROOT=iphoneos", "-DCMAKE_OSX_DEPLOYMENT_TARGET=16.0"]);
        }
        assert!(configure.status().expect("CMake required for embedded ChucK").success(), "ChucK configure failed");
        assert!(Command::new("cmake").arg("--build").arg(&native)
            .args(["--target", "mirror_chuck", "--parallel", "2"])
            .status().expect("ChucK native build required").success(), "ChucK native build failed");
        println!("cargo:rustc-link-search=native={}", native.display());
        println!("cargo:rustc-link-lib=static=mirror_chuck");
        if windows {
            println!("cargo:rustc-link-lib=stdc++");
            println!("cargo:rustc-link-lib=ws2_32");
            println!("cargo:rustc-link-lib=advapi32");
            // Match the desktop workstation's startup stack requirements on PE.
            println!("cargo:rustc-link-arg-bin=wormwood=-Wl,--stack,8388608");
        }
        if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            println!("cargo:rustc-link-lib=dylib=mirror_sndfile");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", native.display());
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        }
        if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            println!("cargo:rustc-link-lib=dylib=mirror_sndfile");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", native.display());
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib");
            println!("cargo:rustc-link-lib=stdc++");
            println!("cargo:rustc-link-lib=dl");
        }
    }
    for (directory, shader, output) in [
        ("Procedures/Shaders", "triangle.vert", "triangle.vert.spv"),
        ("Procedures/Shaders", "workstation.vert", "workstation.vert.spv"),
        ("Procedures/Shaders", "workstation.frag", "workstation.frag.spv"),
        ("Procedures/Shaders", "vegetation.vert", "vegetation.vert.spv"),
        ("Procedures/Shaders", "vegetation.frag", "vegetation.frag.spv"),
        ("Procedures/Shaders", "vegetation.shadow.vk.frag", "vegetation.shadow.spv"),
        ("Procedures/Shaders", "triangle.frag", "triangle.frag.spv"),
        ("Procedures/Water/Shaders", "water.vert", "water.vert.spv"),
        ("Procedures/Water/Shaders", "water.frag", "water.frag.spv"),
        ("Procedures/Water/Shaders", "composite.vert", "water-composite.vert.spv"),
        ("Procedures/Water/Shaders", "composite.frag", "water-composite.frag.spv"),
    ] {
        let source = format!("{directory}/{shader}");
        println!("cargo:rerun-if-changed={source}");
        let result = Command::new(
            env::var_os("WORMWOOD_GLSLANG").unwrap_or_else(|| "glslangValidator".into()),
        )
        .args(["-V", &source, "-o"])
        .arg(out.join(output))
        .output()
        .expect("glslangValidator is required");
        assert!(
            result.status.success(),
            "SPIR-V compilation failed: {}",
            String::from_utf8_lossy(&result.stdout)
        );
    }
}
