use std::{env, fs, path::PathBuf};

fn main() {
    println!(r#"cargo:rustc-check-cfg=cfg(feature, values("horizon-live-solo"))"#);
    println!("cargo:rerun-if-changed=src/cube.wgsl");
    println!("cargo:rustc-check-cfg=cfg(horizon_relief)");
    println!("cargo:rustc-check-cfg=cfg(horizon_first_run_payload)");
    println!("cargo:rerun-if-env-changed=XR_HORIZON_FIRST_RUN_PAYLOAD");
    if env::var("XR_HORIZON_FIRST_RUN_PAYLOAD").as_deref() == Ok("1")
        && env::var_os("CARGO_FEATURE_HORIZON_LIVE_SOLO").is_some()
    {
        println!("cargo:rustc-cfg=horizon_first_run_payload");
    }
    println!("cargo:rerun-if-env-changed=XR_HORIZON_RELIEF");
    if env::var("XR_HORIZON_RELIEF").as_deref() == Ok("1") {
        let generator = "../../tools/original-media/build.py";
        println!("cargo:rerun-if-changed={generator}");
        println!("cargo:rerun-if-changed=../../tools/original-media/terrain.py");
        println!("cargo:rerun-if-changed=../../tools/original-media/surfaces.py");
        println!("cargo:rerun-if-changed=../../tools/original-media/items.py");
        let target = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("relief.rgba");
        assert!(
            std::process::Command::new("python3")
                .args([generator, "--demo-atlas"])
                .arg(target)
                .status()
                .expect("start original-media generator")
                .success(),
            "generate Horizon Relief atlas"
        );
        println!("cargo:rustc-cfg=horizon_relief");
    }
    if env::var_os("CARGO_FEATURE_HORIZON_LIVE_SOLO").is_some() {
        let generator = "../../tools/original-media/build.py";
        println!("cargo:rerun-if-changed={generator}");
        println!("cargo:rerun-if-changed=../../tools/original-media/terrain.py");
        println!("cargo:rerun-if-changed=../../tools/original-media/surfaces.py");
        println!("cargo:rerun-if-changed=../../tools/original-media/items.py");
        let target = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("solo-relief");
        assert!(
            std::process::Command::new("python3")
                .args([generator, "--solo-textures"])
                .arg(target)
                .status()
                .expect("start original-media generator")
                .success(),
            "generate the default solo Relief texture layer"
        );
    }
    #[cfg(feature = "horizon-terrain-probe")]
    terrain_abi();
    let source = include_str!("src/cube.wgsl");
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::IMMEDIATES,
    )
    .validate(&module)
    .unwrap();
    // Projection already maps the Vulkan clip coordinates (positive viewport height).
    let options = naga::back::spv::Options {
        flags: naga::back::spv::WriterFlags::empty(),
        ..Default::default()
    };
    let code = naga::back::spv::write_vec(&module, &info, &options, None).unwrap();
    let bytes: Vec<_> = code.into_iter().flat_map(u32::to_le_bytes).collect();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cube.spv"),
        bytes,
    )
    .unwrap();
}

#[cfg(feature = "horizon-terrain-probe")]
fn terrain_abi() {
    // Derive offsets from the actual shader so changes to Horizon's desktop
    // uniforms cannot silently shift the corresponding XR fields.
    let path = "../../crates/horizon-client-render/src/terrain.wgsl";
    println!("cargo:rerun-if-changed={path}");
    println!("cargo:rerun-if-changed=src/terrain_shader.wgsl.rs");
    let shader = include!("src/terrain_shader.wgsl.rs");
    let module = naga::front::wgsl::parse_str(shader)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(shader)));
    let globals = module
        .types
        .iter()
        .find_map(|(_, t)| {
            if t.name.as_deref() == Some("Globals")
                && let naga::TypeInner::Struct { members, span } = &t.inner
            {
                return Some((members, span));
            }
            None
        })
        .expect("Horizon terrain Globals struct");
    let mut abi = format!("const SIZE: usize = {};\n", globals.1);
    for (name, width) in [
        ("view_proj", 64),
        ("fog_color", 16),
        ("fog", 16),
        ("filtering", 16),
        ("view_origin", 16),
    ] {
        let i = globals
            .0
            .iter()
            .position(|m| m.name.as_deref() == Some(name))
            .expect(name);
        let offset = globals.0[i].offset;
        let end = globals.0.get(i + 1).map_or(*globals.1, |m| m.offset);
        assert_eq!(end - offset, width, "Horizon uniform ABI changed: {name}");
        abi.push_str(&format!(
            "const {}: usize = {offset};\n",
            name.to_ascii_uppercase()
        ));
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("terrain_abi.rs"),
        abi,
    )
    .unwrap();
}
