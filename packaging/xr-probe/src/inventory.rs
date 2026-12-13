//! The native playtest uses Horizon's desktop creative-grid layout; input
//! adapters turn finger positions and a controller ray into the same slot ids.
use glam::{Mat4, Vec2, Vec3};

use crate::{
    build_palette::Block,
    demo_crafting::{BENCH_INPUT, CAPACITY, INPUT, RESULT, Stack, oak_planks, slabs, workbench},
    inventory_save::{Snapshot, Store},
};
use anyhow::Context;

#[path = "../../../crates/horizon-client/src/creative_layout.rs"]
mod layout;
const BODY: Vec2 = Vec2::new(layout::WIDTH, layout::HEIGHT);
pub(crate) const PANEL_ORIGIN: Vec2 = Vec2::new(0., -layout::TAB_ROW_DEPTH);
pub(crate) const SIZE: Vec2 = Vec2::new(layout::WIDTH, 194.);
const TABLE_BODY: Vec2 = Vec2::new(176., 166.);
pub(crate) const CLOSE: usize = 999;
pub(crate) const ICON: usize = 1000;
const TAB_BLOCKS: usize = 1001;
const TAB_SEARCH: usize = 1002;
const TAB_PLAYER: usize = 1003;
const QUERY_FIELD: usize = 1004;
const TRASH: usize = 1005;
const ERASE: usize = 1026;
const KEY_DONE: usize = 1027;
const KEY_FIRST: usize = 1100;
const KEYS: &[u8; 26] = b"qwertyuiopasdfghjklzxcvbnm";
const QUERY_MAX: usize = 16;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Blocks,
    Search,
    Player,
}
const TABS: [(Tab, usize, u32, bool, &str); 3] = [
    (Tab::Blocks, TAB_BLOCKS, 0, true, "BLOCS"),
    (Tab::Search, TAB_SEARCH, 6, true, "RECH"),
    (Tab::Player, TAB_PLAYER, 6, false, "SAC"),
];
const FIELD: Vec2 = Vec2::new(82., 6.);
const FIELD_SIZE: Vec2 = Vec2::new(80., 9.);
const SIDE: f32 = 18.;
const WRIST_BAR_AT: Vec2 = Vec2::new(12., 50.);
const WRIST_BAR_SIZE: Vec2 = Vec2::new(171., 34.);
const WRIST_BAR_STEP: f32 = 18.;
const CATALOG: [Block; 5] = [
    Block::Stone,
    Block::Dirt,
    Block::Grass,
    Block::OakLog,
    Block::OakPlanks,
];

#[derive(Default)]
pub(crate) struct Edge(bool);
impl Edge {
    pub(crate) fn update(&mut self, value: Option<bool>) -> bool {
        match value {
            None => self.0 = false,
            Some(false) => self.0 = true,
            Some(true) => return std::mem::take(&mut self.0),
        }
        false
    }
}

pub(crate) struct Inventory {
    pub(crate) open: bool,
    pub(crate) hotbar: [Option<Stack>; 9],
    pub(crate) active: usize,
    held: Option<Stack>,
    storage: [Option<Stack>; 27],
    craft: [Option<Stack>; 4],
    bench: [Option<Stack>; 9],
    table_open: bool,
    tab: Tab,
    query: String,
    keyboard: bool,
    // The slot vacated by a hotbar click, available to return its item on close.
    source: Option<usize>,
    save: Option<Store>,
    failed: bool,
}
impl Default for Inventory {
    fn default() -> Self {
        Self {
            open: false,
            hotbar: [
                Some(Stack::one(Block::Stone)),
                Some(Stack::one(Block::Dirt)),
                Some(Stack::one(Block::Grass)),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            active: 0,
            held: None,
            storage: [None; 27],
            craft: [None; 4],
            bench: [None; 9],
            table_open: false,
            tab: Tab::default(),
            query: String::new(),
            keyboard: false,
            source: None,
            save: None,
            failed: false,
        }
    }
}

impl Inventory {
    pub(crate) fn for_scene(live: bool, demo_path: Option<&std::path::Path>) -> Self {
        if live {
            // The real server owns Solo player data, not the demo inventory store.
            Self::default()
        } else {
            Self::with_storage(demo_path)
        }
    }

    pub(crate) fn with_storage(path: Option<&std::path::Path>) -> Self {
        let mut inventory = Self::default();
        match path
            .context("private inventory path unavailable")
            .and_then(Store::open)
        {
            Ok((save, snapshot)) => {
                inventory.save = Some(save);
                if let Some(snapshot) = snapshot {
                    inventory.hotbar = snapshot.hotbar;
                    inventory.storage = snapshot.storage;
                    inventory.craft = snapshot.craft;
                    inventory.bench = snapshot.bench;
                    inventory.active = snapshot.active;
                }
            }
            Err(error) => {
                inventory.failed = true;
                crate::info(format_args!(
                    "Creative inventory save unavailable: {error:#}"
                ));
            }
        }
        inventory
    }

    #[cfg(any(target_os = "android", test))]
    pub(crate) fn storage_failed(&self) -> bool {
        self.failed
    }

    fn snapshot(&self) -> Snapshot {
        let mut snap = Snapshot {
            hotbar: self.hotbar,
            storage: self.storage,
            craft: self.craft,
            bench: self.bench,
            active: self.active,
        };
        // A genuine item temporarily held on the cursor belongs to its
        // reserved vacant slot after a crash. Catalogue copies aren't saved
        // until they are deposited.
        if let (Some(slot), Some(block)) = (self.source, self.held) {
            let at = if slot < 9 {
                &mut snap.hotbar[slot]
            } else if slot < 36 {
                &mut snap.storage[slot - 9]
            } else {
                if slot < BENCH_INPUT {
                    &mut snap.craft[slot - INPUT]
                } else {
                    &mut snap.bench[slot - BENCH_INPUT]
                }
            };
            if at.is_none() {
                *at = Some(block);
            }
        }
        snap
    }

    fn transact(&mut self, action: impl FnOnce(&mut Self)) {
        let prior = self.snapshot();
        let live = (
            self.hotbar,
            self.storage,
            self.craft,
            self.bench,
            self.active,
            self.held,
            self.source,
        );
        action(self);
        let next = self.snapshot();
        if prior == next {
            return;
        }
        if let Some(save) = &self.save
            && !self.failed
        {
            match save.commit(next) {
                Ok(()) => return,
                Err(error) => {
                    self.failed = true;
                    crate::info(format_args!(
                        "Creative inventory change not saved: {error:#}"
                    ));
                }
            }
        }
        // Unavailable storage still allows using the current kit and changing
        // its active slot for the session, but not silently changing contents.
        if self.failed
            && (prior.hotbar != next.hotbar
                || prior.storage != next.storage
                || prior.craft != next.craft
                || prior.bench != next.bench)
        {
            (
                self.hotbar,
                self.storage,
                self.craft,
                self.bench,
                self.active,
                self.held,
                self.source,
            ) = live;
        }
    }

    pub(crate) fn block(&self) -> Option<Block> {
        self.hotbar[self.active].map(|stack| stack.block)
    }

    pub(crate) fn cycle(&mut self) {
        self.transact(|inventory| {
            inventory.active = (1..=9)
                .map(|d| (inventory.active + d) % 9)
                .find(|&slot| inventory.hotbar[slot].is_some())
                .unwrap_or(inventory.active);
        });
    }

    pub(crate) fn toggle(&mut self) {
        if self.open {
            self.return_held();
            self.keyboard = false;
            self.table_open = false;
        }
        self.open = !self.open;
    }

    fn item_mut(&mut self, slot: usize) -> &mut Option<Stack> {
        if slot < 9 {
            &mut self.hotbar[slot]
        } else if slot < 36 {
            &mut self.storage[slot - 9]
        } else if slot < BENCH_INPUT {
            &mut self.craft[slot - INPUT]
        } else {
            &mut self.bench[slot - BENCH_INPUT]
        }
    }

    fn return_held(&mut self) {
        if let Some(slot) = self.source.take()
            && self.item_mut(slot).is_none()
        {
            *self.item_mut(slot) = self.held;
        }
        self.held = None;
    }

    fn catalogue(&self, index: usize) -> Option<Block> {
        if self.tab != Tab::Search || self.query.is_empty() {
            return CATALOG.get(index).copied();
        }
        CATALOG
            .into_iter()
            .filter(|block| {
                let [english, french, id] = match block {
                    Block::Stone => ["stone", "pierre", "minecraft:stone"],
                    Block::Dirt => ["dirt", "terre", "minecraft:dirt"],
                    Block::Grass => ["grass block", "bloc herbe", "minecraft:grass_block"],
                    Block::OakLog => ["oak log", "buche de chene", "minecraft:oak_log"],
                    Block::OakPlanks => ["oak planks", "planches de chene", "minecraft:oak_planks"],
                    Block::StoneSlab => ["stone slab", "dalle de pierre", "minecraft:stone_slab"],
                    Block::OakSlab => ["oak slab", "dalle de chene", "minecraft:oak_slab"],
                    Block::CraftingTable => {
                        ["crafting table", "etabli", "minecraft:crafting_table"]
                    }
                };
                [english, french, id]
                    .iter()
                    .any(|term| term.contains(&self.query))
            })
            .nth(index)
    }

    pub(crate) fn open_table(&mut self) {
        if self.open {
            return;
        }
        self.open = true;
        self.table_open = true;
        self.keyboard = false;
    }

    pub(crate) fn drop_slot(&self, slot: usize) -> bool {
        if self.table_open {
            slot < 36 || (BENCH_INPUT..BENCH_INPUT + 9).contains(&slot)
        } else {
            slot < 9
                || (self.tab == Tab::Player && (slot < 36 || (INPUT..INPUT + 4).contains(&slot)))
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn drag_source(&self, slot: usize) -> bool {
        self.drop_slot(slot) || (layout::DISPLAY..layout::DISPLAY + 45).contains(&slot)
    }

    pub(crate) fn press(&mut self, slot: usize) {
        self.transact(|inventory| inventory.apply_press(slot));
    }

    fn apply_press(&mut self, slot: usize) {
        if slot == ICON || (slot == CLOSE && self.open) {
            self.toggle();
            return;
        }
        if !self.open {
            if slot < 9 {
                self.active = slot;
            }
            return;
        }
        if !self.table_open
            && let Some(&(tab, ..)) = TABS.iter().find(|(_, id, ..)| *id == slot)
        {
            if self.tab != tab {
                self.keyboard = false;
                self.tab = tab;
                if tab == Tab::Search {
                    self.query.clear();
                }
            }
            return;
        }
        match slot {
            QUERY_FIELD if self.tab == Tab::Search => self.keyboard = true,
            KEY_DONE if self.keyboard => self.keyboard = false,
            ERASE if self.keyboard => {
                self.query.pop();
            }
            KEY_FIRST.. if self.keyboard => {
                if self.query.len() < QUERY_MAX
                    && let Some(&key) = KEYS.get(slot - KEY_FIRST)
                {
                    self.query.push(char::from(key));
                }
            }
            TRASH if !self.table_open && self.tab == Tab::Player => {
                self.held = None;
                self.source = None;
            }
            RESULT if self.table_open || self.tab == Tab::Player => self.craft_result(),
            _ if self.drop_slot(slot) => {
                let current = *self.item_mut(slot);
                if (INPUT..BENCH_INPUT + 9).contains(&slot)
                    && self.source != Some(slot)
                    && let Some(held) = self.held
                    && current.is_none_or(|stack| stack.block == held.block)
                {
                    let count = current.map_or(0, |stack| stack.count);
                    if count == CAPACITY {
                        return;
                    }
                    *self.item_mut(slot) = Some(Stack {
                        count: count + 1,
                        ..held
                    });
                    self.held = (held.count > 1).then_some(Stack {
                        count: held.count - 1,
                        ..held
                    });
                    if self.held.is_none() {
                        self.source = None;
                    }
                    return;
                }

                if let Some(held) = self.held {
                    if let Some(current) = current
                        && current.block == held.block
                    {
                        let amount = held.count.min(CAPACITY - current.count);
                        if amount == 0 {
                            return;
                        }
                        *self.item_mut(slot) = Some(Stack {
                            count: current.count + amount,
                            ..current
                        });
                        self.held = (held.count > amount).then_some(Stack {
                            count: held.count - amount,
                            ..held
                        });
                        if self.held.is_none() {
                            self.source = None;
                        }
                        return;
                    }
                    // In creative mode the item picked from the catalogue was
                    // copied, not removed. Reserve a place for any real item
                    // it displaces so closing the picker never trashes it.
                    let origin = if current.is_some() {
                        self.source
                            .filter(|&o| o != slot && self.item_mut(o).is_none())
                            .or_else(|| (0..36).find(|&o| o != slot && self.item_mut(o).is_none()))
                    } else {
                        None
                    };
                    if current.is_some() && origin.is_none() {
                        return;
                    }
                    *self.item_mut(slot) = Some(held);
                    self.held = current;
                    self.source = origin;
                } else {
                    self.held = self.item_mut(slot).take();
                    self.source = current.map(|_| slot);
                }
            }
            layout::DISPLAY.. if self.tab != Tab::Player => {
                if let Some(block) = self.catalogue(slot - layout::DISPLAY) {
                    self.return_held();
                    self.held = Some(Stack::one(block));
                }
            }
            _ => {}
        }
    }

    fn craft_result(&mut self) {
        if self.held.is_some() {
            return;
        }
        let Some((ingredient_slots, output)) = self.recipe() else {
            return;
        };
        let Some(origin) = (0..36).find(|&slot| self.item_mut(slot).is_none()) else {
            return;
        };
        for slot in ingredient_slots.into_iter().flatten() {
            let at = self.item_mut(slot);
            let ingredient = at.expect("matched recipe ingredient");
            *at = (ingredient.count > 1).then_some(Stack {
                count: ingredient.count - 1,
                ..ingredient
            });
        }
        self.held = Some(output);
        self.source = Some(origin);
    }

    fn recipe(&self) -> Option<([Option<usize>; 4], Stack)> {
        let (grid, width, offset): (&[Option<Stack>], _, _) = if self.table_open {
            (&self.bench, 3, BENCH_INPUT)
        } else {
            (&self.craft, 2, INPUT)
        };
        if let Some((slot, output)) = oak_planks(grid) {
            return Some(([Some(slot + offset), None, None, None], output));
        }
        if let Some((slots, output)) = slabs(grid, width) {
            return Some((
                [
                    Some(slots[0] + offset),
                    Some(slots[1] + offset),
                    Some(slots[2] + offset),
                    None,
                ],
                output,
            ));
        }
        let (slots, output) = workbench(grid, width)?;
        Some((slots.map(|slot| Some(slot + offset)), output))
    }

    pub(crate) fn at(&self, uv: Vec2) -> Option<usize> {
        if !self.open {
            return None;
        }
        if inside(uv, Vec2::new(173., 4.), Vec2::new(18., 15.)) {
            return Some(CLOSE);
        }
        if self.table_open {
            return (0..36)
                .chain(BENCH_INPUT..BENCH_INPUT + 9)
                .chain([RESULT])
                .find(|&slot| inside(uv, table_slot_min(slot), Vec2::splat(SIDE)));
        }
        for &(_, slot, col, top, _) in &TABS {
            if inside(uv, tab_at(col, top), Vec2::new(26., 28.)) {
                return Some(slot);
            }
        }
        if self.tab == Tab::Search && inside(uv, FIELD, FIELD_SIZE) {
            return Some(QUERY_FIELD);
        }
        if self.tab == Tab::Player
            && let Some(slot) = (INPUT..INPUT + 4)
                .chain([RESULT])
                .find(|&slot| inside(uv, craft_slot_min(slot), Vec2::splat(SIDE)))
        {
            return Some(slot);
        }
        if self.tab == Tab::Player && inside(uv, Vec2::new(172., 111.), Vec2::splat(SIDE)) {
            return Some(TRASH);
        }
        if self.keyboard && (53. ..108.).contains(&uv.y) {
            return keys()
                .find(|&(_, at, size, _)| inside(uv, at, size))
                .map(|(slot, ..)| slot);
        }
        let visible = if self.tab == Tab::Player {
            9..36
        } else {
            layout::DISPLAY..layout::DISPLAY + 45
        };
        (0..9)
            .chain(visible)
            .find(|&slot| inside(uv, slot_min(slot), Vec2::splat(SIDE)))
    }

    pub(crate) fn panel(
        &self,
        hover: Option<usize>,
        cursor: Option<Vec2>,
        emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
    ) {
        if !self.open {
            return;
        }
        if self.table_open {
            self.table_panel(hover, cursor, emit);
            return;
        }
        let text = crate::inventory_text::draw;
        for &(tab, id, col, top, label) in &TABS {
            let at = tab_at(col, top);
            let tint = if tab == self.tab {
                [0.82, 0.82, 0.82, 1.]
            } else if hover == Some(id) {
                [0.72, 0.72, 0.72, 1.]
            } else {
                [0.57, 0.57, 0.57, 1.]
            };
            emit(at, Vec2::new(26., 28.), [0.31, 0.31, 0.31, 1.]);
            emit(at + Vec2::new(1., 1.), Vec2::new(24., 26.), tint);
            text(
                label,
                at + Vec2::new(3., 12.),
                1.,
                [0.12, 0.12, 0.13, 1.],
                emit,
            );
        }
        emit(Vec2::ZERO, BODY, [0.26, 0.26, 0.27, 1.]);
        emit(
            Vec2::splat(2.),
            BODY - Vec2::splat(4.),
            [0.80, 0.80, 0.80, 1.],
        );
        let ink = [0.19, 0.19, 0.20, 1.];
        match self.tab {
            Tab::Blocks => text("BLOCS", Vec2::new(9., 7.), 1., ink, emit),
            Tab::Search => {
                text("RECHERCHE", Vec2::new(9., 7.), 1., ink, emit);
                emit(FIELD, FIELD_SIZE, [0.28, 0.28, 0.29, 1.]);
                let value = if self.query.is_empty() {
                    "_"
                } else {
                    &self.query
                };
                text(value, FIELD + Vec2::new(3., 2.), 1., [1.; 4], emit);
            }
            Tab::Player => text("INVENTAIRE", Vec2::new(9., 7.), 1., ink, emit),
        }
        if self.tab != Tab::Player {
            emit(
                Vec2::new(175., 18.),
                Vec2::new(14., 112.),
                [0.41, 0.41, 0.41, 1.],
            );
            emit(
                Vec2::new(176., 19.),
                Vec2::new(12., 14.),
                [0.59, 0.59, 0.59, 1.],
            );
        }
        let visible = if self.tab == Tab::Player {
            9..36
        } else {
            layout::DISPLAY..layout::DISPLAY + 45
        };
        for slot in visible.chain(0..9) {
            if self.keyboard && (54. ..109.).contains(&(slot_min(slot).y + 1.)) {
                continue;
            }
            let block = match slot {
                0..9 => self.hotbar[slot],
                9..36 => self.storage[slot - 9],
                _ => self.catalogue(slot - layout::DISPLAY).map(Stack::one),
            };
            slot_art(
                slot_min(slot),
                block,
                hover == Some(slot),
                slot == self.active,
                emit,
            );
        }
        if self.tab == Tab::Player {
            text("FABRICATION", Vec2::new(97., 7.), 1., ink, emit);
            for slot in INPUT..INPUT + 4 {
                slot_art(
                    craft_slot_min(slot),
                    self.craft[slot - INPUT],
                    hover == Some(slot),
                    false,
                    emit,
                );
            }
            text(">", Vec2::new(137., 32.), 2., ink, emit);
            let result = self.recipe().map(|(_, output)| output);
            slot_art(
                craft_slot_min(RESULT),
                result,
                hover == Some(RESULT),
                result.is_some(),
                emit,
            );
            let at = Vec2::new(172., 111.);
            let tint = if hover == Some(TRASH) {
                [0.47, 0.17, 0.17, 1.]
            } else {
                [0.4, 0.4, 0.4, 1.]
            };
            emit(at, Vec2::splat(18.), tint);
            text("X", at + Vec2::new(6., 4.), 2., [1.; 4], emit);
        }
        if self.keyboard {
            for (slot, at, size, label) in keys() {
                let tint = if hover == Some(slot) {
                    [0.38, 0.62, 0.33, 1.]
                } else {
                    [0.35, 0.35, 0.36, 1.]
                };
                emit(at, size, tint);
                let mut buf = [0; 4];
                let label = label.encode_utf8(&mut buf);
                text(
                    label,
                    at + (size - Vec2::new(4.5, 7.5)) * 0.5,
                    1.5,
                    [1.; 4],
                    emit,
                );
            }
        }
        let close = if hover == Some(CLOSE) {
            [0.72, 0.23, 0.23, 1.]
        } else {
            [0.35, 0.35, 0.35, 1.]
        };
        emit(Vec2::new(176., 3.), Vec2::splat(13.), close);
        for i in 0..7 {
            let p = i as f32;
            emit(Vec2::new(179. + p, 6. + p), Vec2::splat(1.3), [1.; 4]);
            emit(Vec2::new(185. - p, 6. + p), Vec2::splat(1.3), [1.; 4]);
        }
        if self.failed {
            text(
                "SAUV OFF",
                Vec2::new(9., 131.),
                0.75,
                [0.61, 0.05, 0.05, 1.],
                emit,
            );
        }
        if let Some(cursor) = cursor {
            if let Some(held) = self.held {
                // Keep the hovered slot center visible under a carried item.
                item(
                    (cursor + Vec2::new(5., -10.)).clamp(Vec2::ZERO, BODY - Vec2::splat(12.)),
                    12.,
                    held.block,
                    emit,
                );
            }
            emit(
                cursor - Vec2::splat(1.5),
                Vec2::splat(3.),
                [1., 0.93, 0.36, 1.],
            );
        }
    }

    pub(crate) fn wrist_hotbar(
        &self,
        hover: Option<usize>,
        emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
    ) {
        emit(WRIST_BAR_AT, WRIST_BAR_SIZE, [0.14, 0.15, 0.18, 1.]);
        crate::inventory_text::draw(
            "BLOCS  X INVENTAIRE",
            WRIST_BAR_AT + Vec2::new(5., 4.),
            1.,
            [0.93, 0.93, 0.96, 1.],
            emit,
        );
        for slot in 0..9 {
            slot_art(
                wrist_bar_slot(slot),
                self.hotbar[slot],
                hover == Some(slot),
                slot == self.active,
                emit,
            );
        }
    }

    fn table_panel(
        &self,
        hover: Option<usize>,
        cursor: Option<Vec2>,
        emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
    ) {
        let text = crate::inventory_text::draw;
        let ink = [0.19, 0.19, 0.20, 1.];
        emit(Vec2::ZERO, TABLE_BODY, [0.26, 0.26, 0.27, 1.]);
        emit(
            Vec2::splat(2.),
            TABLE_BODY - Vec2::splat(4.),
            [0.80, 0.80, 0.80, 1.],
        );
        text("ETABLI", Vec2::new(28., 6.), 1.5, ink, emit);
        text(">", Vec2::new(98., 39.), 2.5, ink, emit);
        text("INVENTAIRE", Vec2::new(8., 73.), 1., ink, emit);
        for slot in (0..36).chain(BENCH_INPUT..BENCH_INPUT + 9).chain([RESULT]) {
            let stack = match slot {
                0..9 => self.hotbar[slot],
                9..36 => self.storage[slot - 9],
                BENCH_INPUT..=118 => self.bench[slot - BENCH_INPUT],
                _ => self.recipe().map(|(_, output)| output),
            };
            slot_art(
                table_slot_min(slot),
                stack,
                hover == Some(slot),
                slot == self.active || (slot == RESULT && stack.is_some()),
                emit,
            );
        }
        // Keep the close hit region in the same position in both modes.
        emit(
            Vec2::new(176., 4.),
            Vec2::splat(13.),
            [0.45, 0.27, 0.27, 1.],
        );
        text("X", Vec2::new(180., 7.), 1.5, [1.; 4], emit);
        if self.failed {
            text(
                "SAUV OFF",
                Vec2::new(8., 162.),
                0.7,
                [0.61, 0.05, 0.05, 1.],
                emit,
            );
        }
        if let Some(cursor) = cursor {
            if let Some(stack) = self.held {
                item(
                    (cursor + Vec2::new(5., -10.)).clamp(Vec2::ZERO, TABLE_BODY - Vec2::splat(12.)),
                    12.,
                    stack.block,
                    emit,
                );
            }
            emit(
                cursor - Vec2::splat(1.5),
                Vec2::splat(3.),
                [1., 0.93, 0.36, 1.],
            );
        }
    }
}

pub(crate) fn inside(point: Vec2, origin: Vec2, size: Vec2) -> bool {
    point.cmpge(origin).all() && point.cmplt(origin + size).all()
}

fn tab_at(col: u32, top: bool) -> Vec2 {
    let (x, y) = layout::tab_position(col, top);
    Vec2::new(x, y)
}

fn keys() -> impl Iterator<Item = (usize, Vec2, Vec2, char)> {
    let size = Vec2::new(16., 16.);
    KEYS.iter()
        .enumerate()
        .map(move |(i, &c)| {
            let (row, col, indent) = match i {
                0..10 => (0, i, 0.),
                10..19 => (1, i - 10, 5.),
                _ => (2, i - 19, 10.),
            };
            (
                KEY_FIRST + i,
                Vec2::new(8. + col as f32 * 17. + indent, 55. + row as f32 * 18.),
                size,
                char::from(c),
            )
        })
        .chain([
            (ERASE, Vec2::new(139., 91.), size, '<'),
            (KEY_DONE, Vec2::new(157., 91.), size, '>'),
        ])
}
fn table_slot_min(slot: usize) -> Vec2 {
    let (x, y) = layout::table_slot_position(slot).expect("known table slot");
    Vec2::new(x - 1., y - 1.)
}
fn craft_slot_min(slot: usize) -> Vec2 {
    let (x, y) = layout::personal_craft_slot_position(slot).expect("known craft slot");
    Vec2::new(x - 1., y - 1.)
}
fn slot_min(slot: usize) -> Vec2 {
    let (x, y) = if (9..36).contains(&slot) {
        layout::inventory_slot_position(slot)
    } else {
        layout::tab_slot_position(slot)
    }
    .expect("known creative slot");
    Vec2::new(x - 1., y - 1.)
}

pub(crate) fn slot_art(
    at: Vec2,
    block: Option<Stack>,
    hover: bool,
    selected: bool,
    emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
) {
    let outline = if selected {
        [1., 0.94, 0.59, 1.]
    } else {
        [0.33, 0.33, 0.34, 1.]
    };
    emit(at, Vec2::splat(18.), outline);
    let bg = if hover {
        [0.91, 0.91, 0.91, 1.]
    } else {
        [0.56, 0.56, 0.56, 1.]
    };
    let inset = if selected { 2. } else { 1. };
    emit(at + Vec2::splat(inset), Vec2::splat(18. - 2. * inset), bg);
    if let Some(block) = block {
        item(at + Vec2::splat(4.), 10., block.block, emit);
        if block.count > 1 {
            let count = block.count.to_string();
            let at = at + Vec2::new(16. - count.len() as f32 * 4., 11.);
            crate::inventory_text::draw(
                &count,
                at + Vec2::splat(0.65),
                1.,
                [0.12, 0.12, 0.12, 1.],
                emit,
            );
            crate::inventory_text::draw(&count, at, 1., [1.; 4], emit);
        }
    }
}

fn item(at: Vec2, size: f32, block: Block, emit: &mut impl FnMut(Vec2, Vec2, [f32; 4])) {
    let [r, g, b, a] = block.color();
    if matches!(block, Block::OakSlab | Block::StoneSlab) {
        let at = at + Vec2::Y * size * 0.30;
        emit(
            at,
            Vec2::new(size, size * 0.52),
            [r * 0.62, g * 0.62, b * 0.62, a],
        );
        emit(at, Vec2::new(size, size * 0.24), [r, g, b, a]);
        return;
    }
    emit(at, Vec2::splat(size), [r * 0.56, g * 0.56, b * 0.56, a]);
    emit(at, Vec2::new(size, size * 0.29), [r, g, b, a]);
    if block == Block::OakLog {
        emit(
            at + Vec2::new(0.20, 0.12) * size,
            Vec2::new(0.59, 0.30) * size,
            [0.95, 0.72, 0.41, 1.],
        );
        emit(
            at + Vec2::new(0.35, 0.21) * size,
            Vec2::new(0.29, 0.12) * size,
            [0.54, 0.35, 0.18, 1.],
        );
    } else if block == Block::OakPlanks {
        for y in [0.34, 0.60, 0.86] {
            emit(
                at + Vec2::Y * size * y,
                Vec2::new(size, size * 0.075),
                [0.42, 0.28, 0.14, 1.],
            );
        }
    }
    if block == Block::Grass {
        let [r, g, b, a] = Block::Dirt.color();
        emit(
            at + Vec2::Y * size * 0.29,
            Vec2::new(size, size * 0.71),
            [r * 0.7, g * 0.7, b * 0.7, a],
        );
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Wrist {
    center: Vec3,
    right: Vec3,
    down: Vec3,
}
impl Wrist {
    const METRES: f32 = 0.00185;
    pub(crate) fn from_grip(grip: Mat4, head: Vec3) -> Option<Self> {
        // OpenXR grip +Z points back toward the wrist. Move down the
        // forearm, then toward the body *across* it without rotating the
        // readable panel away from the head. No elbow tracker is required.
        let hand = grip.w_axis.truncate();
        let forearm = grip.z_axis.truncate().with_y(0.).try_normalize();
        let to_body = (head - hand).with_y(0.).normalize_or_zero();
        let inset = forearm.map_or(to_body, |axis| to_body - axis * to_body.dot(axis));
        let center = grip.transform_point3(Vec3::new(0., 0.07, 0.19)) + 0.10 * inset;
        let toward = (head - center).try_normalize()?;
        let right = Vec3::Y.cross(toward).try_normalize().unwrap_or(Vec3::X);
        let down = right.cross(toward).normalize();
        Some(Self {
            center,
            right,
            down,
        })
    }

    pub(crate) fn in_front(head: Vec3, forward: Vec3) -> Self {
        let forward = forward.with_y(0.).try_normalize().unwrap_or(Vec3::NEG_Z);
        Self {
            center: head + forward * 0.72,
            right: forward.cross(Vec3::Y).normalize(),
            down: Vec3::NEG_Y,
        }
    }

    pub(crate) fn point(self, uv: Vec2) -> Vec3 {
        let p = (uv - PANEL_ORIGIN - SIZE * 0.5) * Self::METRES;
        self.center + self.right * p.x + self.down * p.y
    }

    pub(crate) fn aim(self, origin: Vec3, ray: Vec3) -> Option<(Vec2, Vec3)> {
        let ray = ray.try_normalize()?;
        let normal = self.down.cross(self.right);
        let denom = normal.dot(ray);
        if denom.abs() < 0.001 {
            return None;
        }
        let t = (self.center - origin).dot(normal) / denom;
        if !(0.02..=2.).contains(&t) {
            return None;
        }
        let world = origin + ray * t;
        let delta = world - self.center;
        let uv = Vec2::new(delta.dot(self.right), delta.dot(self.down)) / Self::METRES
            + PANEL_ORIGIN
            + SIZE * 0.5;
        inside(uv, PANEL_ORIGIN, SIZE).then_some((uv, world))
    }
}

pub(crate) struct VrPanel {
    pub(crate) paused: bool,
    #[cfg(target_os = "linux")]
    pub(crate) resume_hint: &'static str,
    pub(crate) stats: Option<crate::frame_stats::Summary>,
    pub(crate) wrist: Wrist,
    pub(crate) hover: Option<usize>,
    pub(crate) cursor: Option<Vec2>,
    pub(crate) ray: Option<(Vec3, Vec3)>,
}

fn wrist_bar_slot(slot: usize) -> Vec2 {
    WRIST_BAR_AT + Vec2::new(5. + slot as f32 * WRIST_BAR_STEP, 12.)
}

impl VrPanel {
    pub(crate) fn pause(
        wrist: Wrist,
        stats: Option<crate::frame_stats::Summary>,
        #[cfg(target_os = "linux")] resume_hint: &'static str,
    ) -> Self {
        Self {
            paused: true,
            #[cfg(target_os = "linux")]
            resume_hint,
            stats,
            wrist,
            hover: None,
            cursor: None,
            ray: None,
        }
    }

    /// The closed inventory presents a compact, directly selectable hotbar.
    /// Return whether the ray landed on its backing plate, including gutters,
    /// so a missed slot cannot break the world behind the interface.
    pub(crate) fn hotbar(
        wrist: Wrist,
        right: Option<Mat4>,
        select: bool,
        inventory: &mut Inventory,
    ) -> (Self, bool) {
        let over = right.and_then(|right| {
            let from = right.w_axis.truncate();
            let (uv, to) = wrist.aim(from, -right.z_axis.truncate())?;
            inside(uv, WRIST_BAR_AT, WRIST_BAR_SIZE).then_some((uv, from, to))
        });
        let hover = over.and_then(|(uv, _, _)| {
            (0..9).find(|&slot| inside(uv, wrist_bar_slot(slot), Vec2::splat(SIDE)))
        });
        if select && let Some(slot) = hover {
            inventory.press(slot);
        }
        let panel = Self {
            paused: false,
            #[cfg(target_os = "linux")]
            resume_hint: "Y POUR REPRENDRE",
            stats: None,
            wrist,
            hover,
            cursor: None,
            ray: over.map(|(_, from, to)| (from, to)),
        };
        (panel, over.is_some())
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn solo_does_not_report_a_missing_demo_inventory_path() {
        let solo = super::Inventory::for_scene(true, None);
        let demo = super::Inventory::for_scene(false, None);
        assert!(!solo.storage_failed());
        assert!(demo.storage_failed());
    }

    use super::*;
    #[test]
    fn left_panel_sits_behind_the_grip_and_inward() {
        let hand = Vec3::new(-0.4, 1.15, -0.5);
        let wrist =
            Wrist::from_grip(Mat4::from_translation(hand), Vec3::new(0., 1.65, 0.)).unwrap();
        let offset = wrist.center - hand;
        assert!(offset.x > 0.05, "toward the body, not the outside");
        assert!(offset.z > 0.18, "farther back along the forearm");
        let from = Vec3::new(0.25, 1.4, -0.3);
        let (uv, hit) = wrist.aim(from, wrist.center - from).unwrap();
        assert!(hit.abs_diff_eq(wrist.center, 1e-5));
        assert!(uv.abs_diff_eq(PANEL_ORIGIN + SIZE * 0.5, 1e-3));
    }

    #[test]
    fn wrist_hotbar_equips_a_pointed_slot_and_shields_the_world() {
        let origin = Vec3::new(0.25, 1.4, -0.25);
        let wrist = Wrist::from_grip(
            Mat4::from_translation(Vec3::new(-0.2, 1.2, -0.5)),
            Vec3::new(0., 1.7, 0.),
        )
        .unwrap();
        let mut inventory = Inventory::default();
        let aim = |uv| Mat4::look_at_rh(origin, wrist.point(uv), Vec3::Y).inverse();
        let hover = aim(wrist_bar_slot(2) + Vec2::splat(9.));
        let (panel, shields_world) = VrPanel::hotbar(wrist, Some(hover), false, &mut inventory);
        assert!(shields_world && panel.ray.is_some());
        assert_eq!(panel.hover, Some(2));
        assert_eq!(inventory.block(), Some(Block::Stone));
        VrPanel::hotbar(wrist, Some(hover), true, &mut inventory);
        assert_eq!(inventory.block(), Some(Block::Grass));

        let gutter = aim(WRIST_BAR_AT + Vec2::new(2., 2.));
        let (panel, shields_world) = VrPanel::hotbar(wrist, Some(gutter), true, &mut inventory);
        assert!(shields_world && panel.hover.is_none());
        assert_eq!(inventory.block(), Some(Block::Grass));

        let outside = aim(WRIST_BAR_AT - Vec2::new(0., 9.));
        let (panel, shields_world) = VrPanel::hotbar(wrist, Some(outside), true, &mut inventory);
        assert!(!shields_world && panel.ray.is_none());
        assert_eq!(inventory.block(), Some(Block::Grass));
    }

    #[test]
    fn creative_click_copies_to_cursor_and_hotbar_without_emptying_catalog() {
        let mut i = Inventory::default();
        i.press(ICON);
        i.press(layout::DISPLAY + 1);
        i.press(4);
        assert_eq!(i.hotbar[4], Some(Stack::one(Block::Dirt)));
        i.press(layout::DISPLAY + 1);
        i.press(6);
        assert_eq!(i.hotbar[6], Some(Stack::one(Block::Dirt)));
        i.press(4);
        i.press(CLOSE);
        assert_eq!(i.hotbar[4], Some(Stack::one(Block::Dirt)));
        i.press(6);
        assert_eq!(i.block(), Some(Block::Dirt));
    }
    #[test]
    fn tracked_right_ray_hits_the_same_slots_as_flat_input() {
        let grip = Mat4::from_translation(Vec3::new(-0.2, 1.2, -0.5));
        let wrist = Wrist::from_grip(grip, Vec3::new(0., 1.7, 0.)).unwrap();
        let mut i = Inventory::default();
        i.toggle();
        let origin = Vec3::new(0.25, 1.4, -0.25);
        for slot in [layout::DISPLAY, layout::DISPLAY + 32, 0, 8] {
            let uv = slot_min(slot) + Vec2::splat(9.);
            let point = wrist.point(uv);
            let (tracked, hit) = wrist.aim(origin, point - origin).unwrap();
            assert!(hit.abs_diff_eq(point, 1e-5));
            assert_eq!(i.at(tracked), Some(slot));
            assert!(wrist.aim(origin, origin - point).is_none());
        }
        assert!(
            wrist
                .aim(origin, wrist.point(SIZE + Vec2::ONE) - origin)
                .is_none()
        );
    }
    #[test]
    fn search_tab_filters_items_and_result_can_be_placed_in_hotbar() {
        let mut i = Inventory::default();
        i.toggle();
        let search = tab_at(6, true) + Vec2::new(8., 8.);
        let slot = i.at(search).unwrap();
        assert_eq!(slot, TAB_SEARCH);
        i.press(slot);
        i.press(i.at(FIELD + Vec2::ONE).unwrap());
        for key in b"terr" {
            let code = KEY_FIRST + KEYS.iter().position(|c| c == key).unwrap();
            let (_, at, _, _) = keys().find(|&(id, ..)| id == code).unwrap();
            i.press(i.at(at + Vec2::ONE).unwrap());
        }
        i.press(KEY_DONE);
        assert_eq!(i.catalogue(0), Some(Block::Dirt));
        assert_eq!(i.catalogue(1), None);
        i.press(layout::DISPLAY);
        i.press(5);
        assert_eq!(i.hotbar[5], Some(Stack::one(Block::Dirt)));
        // Re-selecting the same tab leaves its query alone.
        i.press(TAB_SEARCH);
        assert_eq!(i.query, "terr");
        i.press(TAB_BLOCKS);
        i.press(TAB_SEARCH);
        assert!(i.query.is_empty());
    }

    #[test]
    fn player_tab_moves_items_into_storage_and_only_discards_with_trash() {
        let mut i = Inventory::default();
        i.toggle();
        i.press(i.at(tab_at(6, false) + Vec2::splat(18.)).unwrap());
        assert_eq!(i.at(slot_min(14) + Vec2::splat(8.)), Some(14));
        i.press(2);
        i.press(14);
        assert_eq!(i.storage[5], Some(Stack::one(Block::Grass)));
        assert_eq!(i.hotbar[2], None);
        i.press(14);
        i.press(TRASH);
        i.toggle();
        assert_eq!(i.storage[5], None);
    }

    #[test]
    fn closing_after_creative_replacement_returns_the_displaced_item() {
        let mut i = Inventory::default();
        i.toggle();
        i.press(layout::DISPLAY + 1);
        i.press(0);
        i.toggle();
        assert_eq!(i.hotbar[0], Some(Stack::one(Block::Dirt)));
        assert_eq!(i.hotbar[3], Some(Stack::one(Block::Stone)));
    }

    fn kit_test_dir(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "horizon-kit-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ))
    }

    #[test]
    fn kit_restarts_with_storage_hotbar_active_and_recovered_cursor() {
        let root = kit_test_dir("restart");
        let regions = root.join("region");
        let demo = root.join("generated-demo");
        std::fs::create_dir_all(&demo).unwrap();
        let other_save = demo.join("edits-v1.bin");
        std::fs::write(&other_save, b"separate terrain").unwrap();
        {
            let mut i = Inventory::with_storage(Some(&regions));
            assert!(!i.failed);
            let busy = Inventory::with_storage(Some(&regions));
            assert!(busy.failed);
            i.toggle();
            i.press(layout::DISPLAY + 1);
            i.press(8);
            i.press(TAB_PLAYER);
            i.press(2);
            i.press(35);
            i.toggle();
            i.press(8);
            i.toggle();
            i.press(35); // Process can disappear with the item on the cursor.
            assert_eq!(i.storage[26], None);
            assert_eq!(i.held, Some(Stack::one(Block::Grass)));
        }
        let i = Inventory::with_storage(Some(&regions));
        assert_eq!(i.active, 8);
        assert_eq!(i.hotbar[8], Some(Stack::one(Block::Dirt)));
        assert_eq!(i.hotbar[2], None);
        assert_eq!(i.storage[26], Some(Stack::one(Block::Grass)));
        assert!(i.held.is_none());
        assert_eq!(std::fs::read(other_save).unwrap(), b"separate terrain");
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupt_kit_remains_intact_and_protects_contents() {
        let root = kit_test_dir("corrupt");
        let dir = root.join("player-kit");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("inventory.bin");
        std::fs::write(&file, b"HZKIT001broken").unwrap();
        let mut i = Inventory::with_storage(Some(&root.join("region")));
        assert!(i.failed);
        i.toggle();
        i.press(layout::DISPLAY + 1);
        i.press(8);
        assert_eq!(i.hotbar[8], None);
        assert_eq!(std::fs::read(file).unwrap(), b"HZKIT001broken");
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn write_error_rolls_back_deposit_and_keeps_previous_snapshot() {
        let root = kit_test_dir("write");
        let regions = root.join("region");
        let dir = root.join("player-kit");
        let mut i = Inventory::with_storage(Some(&regions));
        i.press(1);
        let file = dir.join("inventory.bin");
        let previous = std::fs::read(&file).unwrap();
        std::fs::create_dir(dir.join("inventory.tmp")).unwrap();
        i.toggle();
        i.press(layout::DISPLAY + 1);
        i.press(8);
        assert!(i.failed);
        assert_eq!(i.hotbar[8], None);
        assert_eq!(std::fs::read(file).unwrap(), previous);
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn old_kit_upgrades_and_wood_reloads_after_catalogue_search() {
        let root = kit_test_dir("wood");
        let regions = root.join("region");
        let dir = root.join("player-kit");
        std::fs::create_dir_all(&dir).unwrap();
        let mut old = [0; 45];
        old[..8].copy_from_slice(b"HZKIT001");
        old[8] = 5;
        old[14] = 1; // Stone in hotbar slot 5.
        old[18] = 3; // Grass in storage slot 0.
        let file = dir.join("inventory.bin");
        std::fs::write(&file, old).unwrap();
        {
            let mut i = Inventory::with_storage(Some(&regions));
            assert_eq!(i.active, 5);
            assert_eq!(i.hotbar[5], Some(Stack::one(Block::Stone)));
            assert_eq!(i.storage[0], Some(Stack::one(Block::Grass)));
            i.toggle();
            i.press(TAB_SEARCH);
            i.press(QUERY_FIELD);
            for key in b"chene" {
                i.press(KEY_FIRST + KEYS.iter().position(|c| c == key).unwrap());
            }
            i.press(KEY_DONE);
            assert_eq!(i.catalogue(0), Some(Block::OakLog));
            assert_eq!(i.catalogue(1), Some(Block::OakPlanks));
            assert_eq!(i.catalogue(2), None);
            i.press(layout::DISPLAY);
            i.press(6);
            i.press(layout::DISPLAY + 1);
            i.press(7);
        }
        let i = Inventory::with_storage(Some(&regions));
        assert_eq!(i.active, 5);
        assert_eq!(i.hotbar[6], Some(Stack::one(Block::OakLog)));
        assert_eq!(i.hotbar[7], Some(Stack::one(Block::OakPlanks)));
        assert!(std::fs::read(file).unwrap().starts_with(b"HZKIT004"));
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn crafted_stack_recovers_after_restart_before_delivery_to_a_slot() {
        let root = kit_test_dir("craft-restart");
        let regions = root.join("region");
        let start = INPUT + 3;
        let plank_stack = Stack {
            block: Block::OakPlanks,
            count: 4,
        };
        {
            let mut i = Inventory::with_storage(Some(&regions));
            i.toggle();
            i.press(layout::DISPLAY + 3); // Oak log in the creative catalogue.
            i.press(TAB_PLAYER);
            i.press(i.at(craft_slot_min(start) + Vec2::splat(8.)).unwrap());
            assert_eq!(i.craft[3], Some(Stack::one(Block::OakLog)));
            assert_eq!(
                oak_planks(&i.craft).map(|(_, output)| output),
                Some(plank_stack)
            );
            i.press(i.at(craft_slot_min(RESULT) + Vec2::splat(8.)).unwrap());
            assert_eq!(i.held, Some(plank_stack));
            assert_eq!(i.craft, [None; 4]);
        } // Simulates termination before putting away the result.
        let mut i = Inventory::with_storage(Some(&regions));
        assert_eq!(i.hotbar[3], Some(plank_stack));
        assert_eq!(i.craft, [None; 4]);
        assert!(i.held.is_none());
        i.toggle();
        i.press(TAB_PLAYER);
        i.press(RESULT);
        assert!(i.held.is_none());
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn surplus_or_wrong_ingredients_do_not_yield_craft_and_stacks_merge() {
        let mut i = Inventory::default();
        i.toggle();
        i.press(TAB_PLAYER);
        i.craft[0] = Some(Stack {
            block: Block::OakLog,
            count: 2,
        });
        i.craft[1] = Some(Stack::one(Block::Dirt));
        i.press(RESULT);
        assert!(i.held.is_none());
        assert_eq!(i.craft[0].unwrap().count, 2);
        i.craft[1] = None;
        for _ in 0..2 {
            i.press(RESULT);
            i.press(8);
        }
        assert_eq!(i.craft, [None; 4]);
        assert_eq!(
            i.hotbar[8],
            Some(Stack {
                block: Block::OakPlanks,
                count: 8
            })
        );
        assert!(i.held.is_none());
    }

    #[test]
    fn full_storage_cannot_consume_craft_ingredients() {
        let mut i = Inventory::default();
        i.hotbar.fill(Some(Stack::one(Block::Stone)));
        i.storage.fill(Some(Stack::one(Block::Stone)));
        i.craft[0] = Some(Stack::one(Block::OakLog));
        i.toggle();
        i.press(TAB_PLAYER);
        i.press(RESULT);
        assert_eq!(i.craft[0], Some(Stack::one(Block::OakLog)));
        assert!(i.held.is_none());
    }

    #[test]
    fn four_planks_split_into_crafting_cells_and_yield_a_persisted_table() {
        let root = kit_test_dir("table");
        let regions = root.join("region");
        let mut i = Inventory::with_storage(Some(&regions));
        i.toggle();
        i.press(TAB_PLAYER);
        i.craft[0] = Some(Stack::one(Block::OakLog));
        i.press(RESULT);
        assert_eq!(i.held.unwrap().count, 4);
        for slot in INPUT..INPUT + 4 {
            i.press(i.at(craft_slot_min(slot) + Vec2::splat(8.)).unwrap());
        }
        assert!(i.held.is_none());
        assert_eq!(i.recipe().unwrap().1, Stack::one(Block::CraftingTable));
        i.press(RESULT);
        i.press(8);
        i.press(CLOSE);
        i.open_table();
        for slot in BENCH_INPUT..BENCH_INPUT + 9 {
            assert_eq!(i.at(table_slot_min(slot) + Vec2::splat(8.)), Some(slot));
        }
        i.press(CLOSE);
        drop(i);
        let i = Inventory::with_storage(Some(&regions));
        assert_eq!(i.hotbar[8], Some(Stack::one(Block::CraftingTable)));
        assert_eq!(i.craft, [None; 4]);
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn workbench_uses_offset_square_and_keeps_its_grid_distinct() {
        let mut i = Inventory::default();
        i.open_table();
        for slot in [4, 5, 7, 8] {
            i.bench[slot] = Some(Stack::one(Block::OakPlanks));
        }
        i.bench[0] = Some(Stack::one(Block::Dirt));
        assert!(i.recipe().is_none());
        i.bench[0] = None;
        assert_eq!(i.recipe().unwrap().1.block, Block::CraftingTable);
        i.press(CLOSE);
        i.toggle();
        i.press(TAB_PLAYER);
        assert!(i.recipe().is_none());
        assert_eq!(i.bench[4], Some(Stack::one(Block::OakPlanks)));
    }

    #[test]
    fn bench_horizontal_row_crafts_six_saved_slabs_and_leaves_other_stacks_intact() {
        let root = kit_test_dir("slabs");
        let regions = root.join("region");
        let mut i = Inventory::with_storage(Some(&regions));
        i.open_table();
        let planks = Stack {
            block: Block::OakPlanks,
            count: 2,
        };
        i.bench[0] = Some(planks);
        i.bench[3] = Some(planks);
        i.bench[6] = Some(planks);
        assert!(i.recipe().is_none(), "a column is not a recipe");
        i.bench = [None; 9];
        i.bench[3..6].fill(Some(planks));
        i.bench[8] = Some(Stack::one(Block::Stone));
        assert!(
            i.recipe().is_none(),
            "extra ingredients disable the preview"
        );
        i.bench[8] = None;
        let result = i.at(table_slot_min(RESULT) + Vec2::splat(8.)).unwrap();
        i.press(result);
        assert_eq!(
            i.held,
            Some(Stack {
                block: Block::OakSlab,
                count: 6
            })
        );
        i.press(8);
        drop(i);
        let i = Inventory::with_storage(Some(&regions));
        assert_eq!(
            i.hotbar[8],
            Some(Stack {
                block: Block::OakSlab,
                count: 6
            })
        );
        assert_eq!(i.bench[3..6], [Some(Stack::one(Block::OakPlanks)); 3]);
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bench_crafts_six_stone_slabs_and_reloads_the_equipped_stack() {
        let root = kit_test_dir("stone-slabs");
        let regions = root.join("region");
        let mut i = Inventory::with_storage(Some(&regions));
        i.open_table();
        let stone = Stack {
            block: Block::Stone,
            count: 2,
        };
        i.bench[6..9].fill(Some(stone));
        i.bench[7] = Some(Stack::one(Block::OakPlanks));
        assert!(i.recipe().is_none(), "stone and wood cannot be mixed");
        i.bench[7] = Some(stone);

        let result = i.at(table_slot_min(RESULT) + Vec2::splat(8.)).unwrap();
        i.press(result);
        assert_eq!(i.bench[6..9], [Some(Stack::one(Block::Stone)); 3]);
        i.press(8);
        i.toggle();
        let wrist = Wrist::from_grip(
            Mat4::from_translation(Vec3::new(-0.2, 1.2, -0.5)),
            Vec3::new(0., 1.7, 0.),
        )
        .unwrap();
        let origin = Vec3::new(0.25, 1.4, -0.25);
        let target = wrist.point(wrist_bar_slot(8) + Vec2::splat(9.));
        let aim = Mat4::look_at_rh(origin, target, Vec3::Y).inverse();
        VrPanel::hotbar(wrist, Some(aim), true, &mut i);
        drop(i);

        let i = Inventory::with_storage(Some(&regions));
        assert_eq!(i.block(), Some(Block::StoneSlab));
        assert_eq!(
            i.hotbar[8],
            Some(Stack {
                block: Block::StoneSlab,
                count: 6
            })
        );
        drop(i);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trigger_requires_release_after_tracking_loss() {
        let mut e = Edge::default();
        assert!(!e.update(Some(true)));
        assert!(!e.update(Some(false)));
        assert!(e.update(Some(true)));
        assert!(!e.update(Some(true)));
        assert!(!e.update(None));
        assert!(!e.update(Some(true)));
    }
}
