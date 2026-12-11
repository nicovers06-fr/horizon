use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/cube.wgsl");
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
