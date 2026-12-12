concat!(
    include_str!("../../../crates/horizon-shader-api/packs/horizon_hdr/hdr_look.wgsl"),
    include_str!("../../../crates/horizon-client-render/src/hdr_light.wgsl"),
    include_str!("../../../crates/horizon-client-render/src/terrain.wgsl")
)
