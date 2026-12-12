//! Registry for the sample's asset-free subset. The registry/section logic
//! belongs to Horizon; this module only declares states and diagnostic visuals.
use std::{collections::BTreeMap, sync::OnceLock};

use anyhow::{Context, Result};
use horizon_core::nbt::{JavaString, Tag};

use crate::preview_shapes::{
    OAK_SLAB_BOTTOM, OAK_SLAB_DOUBLE, OAK_SLAB_TOP, SLAB_BOTTOM, SLAB_TOP, STAIR_E, STAIR_N,
    STAIR_S, STAIR_W, STONE_SLAB_DOUBLE,
};
use horizon_world::{
    DATA_VERSION,
    chunk::{BlockSection, BlockState},
    registry::{BlockRegistry, BlockStateId},
};

pub(crate) const LOG_Y: u16 = 4;
pub(crate) const LOG_X: u16 = 5;
pub(crate) const LOG_Z: u16 = 6;
pub(crate) const BARK: u16 = 4;
pub(crate) const RINGS: u16 = 5;
pub(crate) const OAK_PLANKS: u16 = 7;
pub(crate) const PLANK_SPRITE: u16 = 6;
pub(crate) const CRAFTING_TABLE: u16 = 8;
pub(crate) const TABLE_TOP: u16 = 7;
pub(crate) const TABLE_SIDE: u16 = 8;
pub(crate) const EXTRA_MATERIALS: [u16; 11] = [
    LOG_Y,
    LOG_X,
    LOG_Z,
    OAK_PLANKS,
    CRAFTING_TABLE,
    OAK_SLAB_BOTTOM,
    OAK_SLAB_TOP,
    SLAB_BOTTOM,
    SLAB_TOP,
    OAK_SLAB_DOUBLE,
    STONE_SLAB_DOUBLE,
];

pub(crate) fn extra_tag(material: u16) -> Tag {
    let (name, props): (_, &[(&str, &str)]) = match material {
        LOG_Y => ("minecraft:oak_log", &[("axis", "y")]),
        LOG_X => ("minecraft:oak_log", &[("axis", "x")]),
        LOG_Z => ("minecraft:oak_log", &[("axis", "z")]),
        OAK_PLANKS => ("minecraft:oak_planks", &[]),
        CRAFTING_TABLE => ("minecraft:crafting_table", &[]),
        OAK_SLAB_BOTTOM => (
            "minecraft:oak_slab",
            &[("type", "bottom"), ("waterlogged", "false")],
        ),
        OAK_SLAB_TOP => (
            "minecraft:oak_slab",
            &[("type", "top"), ("waterlogged", "false")],
        ),
        SLAB_BOTTOM => (
            "minecraft:stone_slab",
            &[("type", "bottom"), ("waterlogged", "false")],
        ),
        SLAB_TOP => (
            "minecraft:stone_slab",
            &[("type", "top"), ("waterlogged", "false")],
        ),
        OAK_SLAB_DOUBLE => (
            "minecraft:oak_slab",
            &[("type", "double"), ("waterlogged", "false")],
        ),
        STONE_SLAB_DOUBLE => (
            "minecraft:stone_slab",
            &[("type", "double"), ("waterlogged", "false")],
        ),
        _ => unreachable!("only declared extra materials have tags"),
    };
    let descriptor = BlockState {
        name: name.into(),
        properties: props
            .iter()
            .map(|&(key, val)| (key.into(), val.into()))
            .collect(),
    };
    let registry = registry();
    let id = registry
        .resolve(&descriptor)
        .expect("known XR material state");
    registry
        .state(id)
        .expect("resolved XR material state")
        .to_nbt()
}

pub(crate) fn registry() -> &'static BlockRegistry {
    static REGISTRY: OnceLock<BlockRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut defaults = BTreeMap::new();
        let mut states = Vec::new();
        let mut state = |name: &str, properties: &[(&str, &str)]| {
            defaults
                .entry(JavaString::from(name))
                .or_insert(Tag::Int(states.len() as i32));
            states.push(
                BlockState {
                    name: name.into(),
                    properties: properties
                        .iter()
                        .copied()
                        .map(|(k, v)| (k.into(), v.into()))
                        .collect(),
                }
                .to_nbt(),
            );
        };
        for name in [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:dirt",
            "minecraft:coarse_dirt",
            "minecraft:stone",
            "minecraft:cobblestone",
            "minecraft:bedrock",
        ] {
            state(name, &[]);
        }
        for snowy in ["false", "true"] {
            state("minecraft:grass_block", &[("snowy", snowy)]);
        }
        for axis in ["y", "x", "z"] {
            state("minecraft:oak_log", &[("axis", axis)]);
        }
        for kind in ["bottom", "top", "double"] {
            state(
                "minecraft:stone_slab",
                &[("type", kind), ("waterlogged", "false")],
            );
        }
        for facing in ["north", "south", "west", "east"] {
            state(
                "minecraft:stone_stairs",
                &[
                    ("facing", facing),
                    ("half", "bottom"),
                    ("shape", "straight"),
                    ("waterlogged", "false"),
                ],
            );
        }
        // Append new registry entries; prior preview state IDs stay stable.
        state("minecraft:oak_planks", &[]);
        state("minecraft:crafting_table", &[]);
        for kind in ["bottom", "top", "double"] {
            state(
                "minecraft:oak_slab",
                &[("type", kind), ("waterlogged", "false")],
            );
        }
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .expect("checked-in XR state declarations are valid")
    })
}

/// Accept the Java-style palette and Horizon's own id/properties encoding.
/// Resolving IDs, applying omitted defaults and validating packed storage
/// remain in Horizon's BlockSection implementation.
pub(crate) fn decode_section(container: &Tag) -> Result<BlockSection<'static>> {
    let mut container = container.clone();
    if let Some(Tag::List(entries)) = container.get_mut("palette") {
        for entry in entries {
            if let Some(name) = entry.get("Name") {
                let mut fields = vec![("id", name.clone())];
                if let Some(properties) = entry.get("Properties") {
                    fields.push(("properties", properties.clone()));
                }
                *entry = Tag::compound(fields);
            }
            // Attach the offending state to a readable diagnostic on fallback.
            let descriptor = BlockState::from_nbt(entry)?;
            registry().resolve(&descriptor).with_context(|| {
                format!("unsupported or invalid preview state: {}", descriptor.name)
            })?;
        }
    }
    Ok(BlockSection::from_nbt(&container, registry())?)
}

/// Canonical network IDs cannot be used with the small preview registry.
#[cfg(feature = "horizon-solo-wire")]
pub(crate) fn server_material(source: &BlockRegistry, wire_id: i32) -> Result<Option<u16>> {
    let descriptor = source
        .state(BlockStateId(u32::try_from(wire_id)?))
        .context("unknown server block state ID")?;
    let id = registry()
        .id(descriptor)
        .with_context(|| format!("unsupported preview state: {}", descriptor.name))?;
    Ok(material(id))
}

/// Choose a render material using the resolved canonical state, not raw tags.
pub(crate) fn material(id: BlockStateId) -> Option<u16> {
    let state = registry().state(id).expect("decoded block state");
    match state.name.as_str() {
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" => None,
        "minecraft:grass_block" => Some(0),
        "minecraft:dirt" | "minecraft:coarse_dirt" => Some(2),
        "minecraft:stone" | "minecraft:cobblestone" | "minecraft:bedrock" => Some(3),
        "minecraft:oak_planks" => Some(OAK_PLANKS),
        "minecraft:crafting_table" => Some(CRAFTING_TABLE),
        "minecraft:oak_log" => match state.properties.get("axis").map(String::as_str) {
            Some("x") => Some(LOG_X),
            Some("y") => Some(LOG_Y),
            Some("z") => Some(LOG_Z),
            _ => unreachable!("preview registry defines valid log axes"),
        },
        "minecraft:oak_slab" => match state.properties.get("type").map(String::as_str) {
            Some("bottom") => Some(OAK_SLAB_BOTTOM),
            Some("top") => Some(OAK_SLAB_TOP),
            Some("double") => Some(OAK_SLAB_DOUBLE),
            _ => unreachable!("validated oak slab type"),
        },
        "minecraft:stone_slab" => match state.properties.get("type").map(String::as_str) {
            Some("bottom") => Some(SLAB_BOTTOM),
            Some("top") => Some(SLAB_TOP),
            Some("double") => Some(STONE_SLAB_DOUBLE),
            _ => unreachable!("validated slab type"),
        },
        "minecraft:stone_stairs" => match state.properties.get("facing").map(String::as_str) {
            Some("north") => Some(STAIR_N),
            Some("south") => Some(STAIR_S),
            Some("west") => Some(STAIR_W),
            Some("east") => Some(STAIR_E),
            _ => unreachable!("validated stairs facing"),
        },
        _ => unreachable!("preview registry declares materials only for supported blocks"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_resolves_default_validates_invalid_and_preserves_axial_state() {
        let state = |axis: Option<&str>| {
            let mut fields = vec![("Name", Tag::String("minecraft:oak_log".into()))];
            if let Some(axis) = axis {
                fields.push((
                    "Properties",
                    Tag::compound([("axis", Tag::String(axis.into()))]),
                ));
            }
            Tag::compound([("palette", Tag::List(vec![Tag::compound(fields)]))])
        };
        let default = decode_section(&state(None)).unwrap().get(0).unwrap();
        let horizontal = decode_section(&state(Some("z"))).unwrap().get(0).unwrap();
        assert_ne!(default, horizontal);
        assert_eq!(
            registry()
                .state(default)
                .unwrap()
                .properties
                .get("axis")
                .unwrap(),
            "y"
        );
        assert_eq!(
            registry()
                .state(horizontal)
                .unwrap()
                .properties
                .get("axis")
                .unwrap(),
            "z"
        );
        assert!(decode_section(&state(Some("bad"))).is_err());
    }
}
