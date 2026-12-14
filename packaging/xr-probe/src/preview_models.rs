//! Original, bundled block models using Horizon's desktop asset pipeline.
use std::sync::OnceLock;

use anyhow::{Context, Result, ensure};
use horizon_assets::{
    bake::{BlockModelTransform, ModelQuad, bake_block_model},
    blockstate::{
        BlockStateDefinition, VariantSet,
        bind::{PropertyValues, SelectedModels},
    },
    model::{CuboidModel, Direction},
    resolve::ModelLibrary,
};
use horizon_world::chunk::BlockState;

use crate::preview_registry::{self, BARK, LOG_X, LOG_Y, LOG_Z, RINGS};

type Cube = [(ModelQuad, u16); 6];

fn build() -> Result<[Cube; 4]> {
    let library = ModelLibrary::new(
        [
            (
                "horizon_xr:block/cube",
                include_str!("../assets/blocks/cube.json"),
            ),
            (
                "horizon_xr:block/log",
                include_str!("../assets/blocks/log.json"),
            ),
            (
                "horizon_xr:block/grass",
                include_str!("../assets/blocks/grass.json"),
            ),
        ]
        .into_iter()
        .map(|(key, json)| Ok((key.to_owned(), CuboidModel::from_json(json)?)))
        .collect::<Result<_>>()?,
    )?;
    let definition =
        BlockStateDefinition::from_json(include_str!("../assets/blocks/log-state.json"))?;
    let registry = preview_registry::registry();
    let states = ["y", "x", "z"].map(|axis| {
        let state = BlockState {
            name: "minecraft:oak_log".into(),
            properties: [("axis".into(), axis.into())].into(),
        };
        registry
            .state(registry.resolve(&state).expect("known preview log"))
            .unwrap()
            .properties
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    });
    let picks = definition.bind(
        &[(
            "axis".into(),
            PropertyValues::Named(["x".into(), "y".into(), "z".into()].into()),
        )]
        .into(),
        &states,
    )?;
    let variants = definition.variants.as_ref().context("log variants")?;
    let mut cubes = Vec::with_capacity(4);
    let bake = |name: &str, rotation| -> Result<Cube> {
        let mut quads = bake_block_model(
            &library.resolve(name)?,
            BlockModelTransform::new(rotation, false),
        )?;
        let mut out = Vec::with_capacity(6);
        for direction in Direction::ALL {
            let at = quads
                .iter()
                .position(|q| q.facing == direction && q.cull == Some(direction))
                .context("missing cube face")?;
            let quad = quads.swap_remove(at);
            let layer = match quad.material.sprite.as_str() {
                "horizon_xr:block/grass_top" => 0,
                "horizon_xr:block/grass_side" => 1,
                "horizon_xr:block/dirt" => 2,
                "horizon_xr:block/bark" => BARK,
                "horizon_xr:block/rings" => RINGS,
                _ => anyhow::bail!("unknown preview sprite {}", quad.material.sprite),
            };
            out.push((quad, layer));
        }
        ensure!(quads.is_empty(), "expected exactly six cube faces");
        out.try_into().map_err(|_| anyhow::anyhow!("expected cube"))
    };
    cubes.push(bake("horizon_xr:block/grass", [0; 3])?);
    for pick in picks {
        let Some(SelectedModels::Variant(index)) = pick else {
            anyhow::bail!("unbound preview log variant");
        };
        let VariantSet::Single(variant) = &variants[index].1 else {
            anyhow::bail!("expected a single preview log model");
        };
        ensure!(!variant.uv_lock, "preview models rotate with the block");
        cubes.push(bake(&variant.model, variant.rotations)?);
    }
    cubes
        .try_into()
        .map_err(|_| anyhow::anyhow!("expected four preview models"))
}

pub(crate) fn cube(material: u16) -> Option<&'static Cube> {
    let index = match material {
        0 => 0,
        LOG_Y => 1,
        LOG_X => 2,
        LOG_Z => 3,
        _ => return None,
    };
    static MODELS: OnceLock<[Cube; 4]> = OnceLock::new();
    Some(&MODELS.get_or_init(|| build().expect("checked-in XR models must be valid"))[index])
}
