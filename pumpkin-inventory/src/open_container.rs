use crate::Container;
use crate::crafting::check_if_matches_crafting;
use pumpkin_data::block::Block;
use pumpkin_data::screen::WindowType;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::item::ItemStack;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Default, Clone, Copy)]
pub struct BrewState {
    pub fuel: i16,
    pub ticks: i16,
    pub ingredient: u16,
}
pub struct OpenContainer {
    pub second: Option<BlockPos>,
    pub brew: Arc<Mutex<BrewState>>,
    // TODO: unique id should be here
    // TODO: should this be uuid?
    players: Vec<i32>,
    container: Arc<Mutex<Box<dyn Container>>>,
    location: Option<BlockPos>,
    block: Option<Block>,
    entity_uuid: Option<[u8; 16]>,
}

impl OpenContainer {
    pub fn vehicle(
        id: i32,
        container: Arc<Mutex<Box<dyn Container>>>,
        entity_uuid: [u8; 16],
    ) -> Self {
        Self {
            second: None,
            brew: Default::default(),
            players: vec![id],
            container,
            location: None,
            block: None,
            entity_uuid: Some(entity_uuid),
        }
    }
    pub fn personal(
        player_id: i32,
        container: Arc<Mutex<Box<dyn Container>>>,
        location: BlockPos,
        block: Block,
    ) -> Self {
        Self {
            second: None,
            brew: Default::default(),
            players: vec![player_id],
            container,
            location: Some(location),
            block: Some(block),
            entity_uuid: None,
        }
    }

    pub fn restored(container: impl Container + 'static, location: BlockPos, block: Block) -> Self {
        Self {
            second: None,
            brew: Default::default(),
            players: Vec::new(),
            container: Arc::new(Mutex::new(Box::new(container))),
            location: Some(location),
            block: Some(block),
            entity_uuid: None,
        }
    }

    pub fn contents(&self) -> Arc<Mutex<Box<dyn Container>>> {
        self.container.clone()
    }
    pub fn brewing_slots(&self) -> Option<Arc<Mutex<Box<dyn Container>>>> {
        self.block
            .as_ref()
            .filter(|b| b.name == "brewing_stand")
            .map(|_| self.container.clone())
    }

    pub async fn snapshot_slots(&self) -> Vec<Option<ItemStack>> {
        let container = self.container.lock().await;
        container
            .all_slots_ref()
            .iter()
            .map(|slot| slot.cloned())
            .collect()
    }

    pub fn try_open(&self, player_id: i32) -> Option<&Arc<Mutex<Box<dyn Container>>>> {
        if !self.players.contains(&player_id) {
            log::debug!("couldn't open container");
            return None;
        }
        let container = &self.container;
        Some(container)
    }

    pub fn add_player(&mut self, player_id: i32) {
        if !self.players.contains(&player_id) {
            self.players.push(player_id);
        }
    }

    pub fn remove_player(&mut self, player_id: i32) {
        if let Some(index) = self.players.iter().enumerate().find_map(|(index, id)| {
            if *id == player_id { Some(index) } else { None }
        }) {
            self.players.remove(index);
        }
    }

    pub fn new_empty_container<C: Container + Default + 'static>(
        player_id: i32,
        location: Option<BlockPos>,
        block: Option<Block>,
    ) -> Self {
        Self {
            second: None,
            brew: Default::default(),
            players: vec![player_id],
            container: Arc::new(Mutex::new(Box::new(C::default()))),
            location,
            block,
            entity_uuid: None,
        }
    }

    pub fn is_location(&self, try_position: BlockPos) -> bool {
        if let Some(location) = self.location {
            location == try_position || self.second == Some(try_position)
        } else {
            false
        }
    }

    pub async fn clear_all_slots(&self) {
        self.container.lock().await.clear_all_slots();
    }

    pub fn clear_all_players(&mut self) {
        self.players.clear();
    }

    pub fn all_player_ids(&self) -> Vec<i32> {
        self.players.clone()
    }

    pub fn get_number_of_players(&self) -> usize {
        self.players.len()
    }

    pub fn get_location(&self) -> Option<BlockPos> {
        self.location
    }

    pub async fn set_location(&mut self, location: Option<BlockPos>) {
        self.location = location;
    }

    pub fn get_block(&self) -> Option<Block> {
        self.block.clone()
    }

    pub fn get_entity_uuid(&self) -> Option<[u8; 16]> {
        self.entity_uuid
    }
}
#[derive(Default)]
pub struct Chest([Option<ItemStack>; 27]);

impl Chest {
    pub fn new() -> Self {
        Self([const { None }; 27])
    }
}
impl Container for Chest {
    fn window_type(&self) -> &'static WindowType {
        &WindowType::Generic9x3
    }

    fn window_name(&self) -> &'static str {
        "Chest"
    }
    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        self.0.iter_mut().collect()
    }

    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        self.0.iter().map(|slot| slot.as_ref()).collect()
    }
}

#[derive(Default)]
pub struct CraftingTable {
    input: [[Option<ItemStack>; 3]; 3],
    output: Option<ItemStack>,
}

impl CraftingTable {
    const SLOT_OUTPUT: usize = 0;
    const SLOT_INPUT_START: usize = 1;
    const SLOT_INPUT_END: usize = 9;
}

impl Container for CraftingTable {
    fn window_type(&self) -> &'static WindowType {
        &WindowType::Crafting
    }

    fn window_name(&self) -> &'static str {
        "Crafting Table"
    }
    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        let slots = vec![&mut self.output];
        let slots = slots
            .into_iter()
            .chain(self.input.iter_mut().flatten())
            .collect();
        slots
    }

    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        let slots = vec![self.output.as_ref()];
        let slots = slots
            .into_iter()
            .chain(self.input.iter().flatten().map(|i| i.as_ref()))
            .collect();
        slots
    }

    fn all_combinable_slots(&self) -> Box<[Option<&ItemStack>]> {
        self.input.iter().flatten().map(|s| s.as_ref()).collect()
    }

    fn all_combinable_slots_mut(&mut self) -> Box<[&mut Option<ItemStack>]> {
        self.input.iter_mut().flatten().collect()
    }

    fn craft(&mut self) -> bool {
        // TODO: Is there a better way to do this?
        let check = [
            [
                self.input[0][0].as_ref(),
                self.input[0][1].as_ref(),
                self.input[0][2].as_ref(),
            ],
            [
                self.input[1][0].as_ref(),
                self.input[1][1].as_ref(),
                self.input[1][2].as_ref(),
            ],
            [
                self.input[2][0].as_ref(),
                self.input[2][1].as_ref(),
                self.input[2][2].as_ref(),
            ],
        ];

        let new_output = check_if_matches_crafting(check);
        let result = new_output != self.output
            || self.input.iter().flatten().any(|s| s.is_some())
            || new_output.is_some();

        self.output = new_output;
        result
    }

    fn crafting_output_slot(&self) -> Option<usize> {
        Some(Self::SLOT_OUTPUT)
    }

    fn slot_in_crafting_input_slots(&self, slot: &usize) -> bool {
        (Self::SLOT_INPUT_START..=Self::SLOT_INPUT_END).contains(slot)
    }
    fn recipe_used(&mut self, overflow: &mut Vec<ItemStack>) {
        let [r0, r1, r2] = &mut self.input;
        let [s0, s1, s2] = r0;
        let [s3, s4, s5] = r1;
        let [s6, s7, s8] = r2;
        let mut slots = [s0, s1, s2, s3, s4, s5, s6, s7, s8];
        crate::crafting::consume_crafting_slots(&mut slots, overflow);
    }
}

#[derive(Clone, Default)]
pub struct FurnaceState {
    pub burn: u16,
    pub duration: u16,
    pub progress: u16,
    pub total: u16,
    pub input: u16,
    pub recipes: Arc<std::collections::BTreeMap<u16, u32>>,
}

impl FurnaceState {
    pub fn properties(&self) -> [u16; 4] {
        [self.burn, self.duration, self.progress, self.total]
    }
}

#[derive(Default)]
pub struct Furnace {
    state: FurnaceState,
    cook: Option<ItemStack>,
    fuel: Option<ItemStack>,
    output: Option<ItemStack>,
}

impl Container for Furnace {
    fn furnace_state(&self) -> Option<FurnaceState> {
        Some(self.state.clone())
    }
    fn set_furnace_state(&mut self, state: FurnaceState) {
        self.state = state;
    }
    fn window_type(&self) -> &'static WindowType {
        &WindowType::Furnace
    }

    fn window_name(&self) -> &'static str {
        "Furnace"
    }
    fn slot_accepts(&self, slot: usize, _stack: &ItemStack) -> bool {
        slot < 2
    }
    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        Box::new([&mut self.cook, &mut self.fuel, &mut self.output])
    }

    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        Box::new([self.cook.as_ref(), self.fuel.as_ref(), self.output.as_ref()])
    }
}

macro_rules! menu {
    ($name:ident, $kind:ident, $size:literal) => {
        pub struct $name([Option<ItemStack>; $size]);
        impl Default for $name {
            fn default() -> Self {
                Self([const { None }; $size])
            }
        }
        impl Container for $name {
            fn window_type(&self) -> &'static WindowType {
                &WindowType::$kind
            }
            fn window_name(&self) -> &'static str {
                stringify!($name)
            }
            fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
                self.0.iter_mut().collect()
            }
            fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
                self.0.iter().map(Option::as_ref).collect()
            }
        }
    };
}
menu!(Dispenser, Generic3x3, 9);

pub struct BrewingStand([Option<ItemStack>; 5]);

impl Default for BrewingStand {
    fn default() -> Self {
        Self([const { None }; 5])
    }
}

impl Container for BrewingStand {
    fn window_type(&self) -> &'static WindowType {
        &WindowType::BrewingStand
    }

    fn window_name(&self) -> &'static str {
        "BrewingStand"
    }

    fn slot_accepts(&self, slot: usize, stack: &ItemStack) -> bool {
        match slot {
            0..=2 => matches!(
                stack.item.registry_key,
                "potion" | "splash_potion" | "lingering_potion" | "glass_bottle"
            ),
            3 => matches!(
                stack.item.registry_key,
                "nether_wart"
                    | "glowstone_dust"
                    | "fermented_spider_eye"
                    | "redstone"
                    | "sugar"
                    | "glistering_melon_slice"
                    | "spider_eye"
                    | "magma_cream"
                    | "blaze_powder"
                    | "ghast_tear"
                    | "rabbit_foot"
                    | "golden_carrot"
                    | "turtle_helmet"
                    | "pufferfish"
                    | "phantom_membrane"
                    | "breeze_rod"
                    | "cobweb"
                    | "slime_block"
                    | "stone"
                    | "gunpowder"
                    | "dragon_breath"
            ),
            4 => stack.item.registry_key == "blaze_powder",
            _ => false,
        }
    }

    fn slot_max_stack(&self, slot: usize, stack: &ItemStack) -> u8 {
        match slot {
            0..=2 => 1,
            _ => stack.item.components.max_stack_size,
        }
    }

    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        self.0.iter_mut().collect()
    }

    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        self.0.iter().map(Option::as_ref).collect()
    }
}

pub struct Enchanting([Option<ItemStack>; 2]);

impl Default for Enchanting {
    fn default() -> Self {
        Self([const { None }; 2])
    }
}

impl Container for Enchanting {
    fn window_type(&self) -> &'static WindowType {
        &WindowType::Enchantment
    }

    fn window_name(&self) -> &'static str {
        "Enchanting"
    }

    fn slot_accepts(&self, slot: usize, stack: &ItemStack) -> bool {
        match slot {
            0 => true,
            1 => stack.item.registry_key == "lapis_lazuli",
            _ => false,
        }
    }

    fn slot_max_stack(&self, slot: usize, stack: &ItemStack) -> u8 {
        match slot {
            0 => 1,
            _ => stack.item.components.max_stack_size,
        }
    }

    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        self.0.iter_mut().collect()
    }

    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        self.0.iter().map(Option::as_ref).collect()
    }
}

menu!(Beacon, Beacon, 1);
menu!(Anvil, Anvil, 3);
menu!(Grindstone, Grindstone, 3);
menu!(Stonecutter, Stonecutter, 2);
menu!(Loom, Loom, 4);
menu!(Lectern, Lectern, 1);
menu!(Merchant, Merchant, 3);
#[derive(Default)]
pub struct Crafter {
    slots: [Option<ItemStack>; 10],
    disabled: u16,
}
impl Container for Crafter {
    fn window_type(&self) -> &'static WindowType {
        &WindowType::Crafter3x3
    }
    fn window_name(&self) -> &'static str {
        "Crafter"
    }
    fn slot_accepts(&self, slot: usize, _stack: &ItemStack) -> bool {
        slot < 9 && (self.disabled & (1 << slot)) == 0
    }
    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        self.slots.iter_mut().collect()
    }
    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        self.slots.iter().map(Option::as_ref).collect()
    }
    fn disabled_slots(&self) -> u16 {
        self.disabled
    }
    fn set_disabled_slots(&mut self, mask: u16) {
        self.disabled = mask & 0x1ff;
        for (index, slot) in self.slots[..9].iter().enumerate() {
            if slot.is_some() {
                self.disabled &= !(1 << index);
            }
        }
    }
}

menu!(Hopper, Hopper, 5);
menu!(DoubleChest, Generic9x6, 54);

menu!(Smithing, Smithing, 4);
menu!(Cartography, CartographyTable, 3);

pub struct HorseMenu {
    slots: Vec<Option<ItemStack>>,
    armor: bool,
    llama: bool,
}
impl HorseMenu {
    pub fn new(armor: bool, chest: bool) -> Self {
        Self {
            slots: vec![None; if chest { 17 } else { 2 }],
            armor,
            llama: false,
        }
    }
    pub fn llama(columns: u8) -> Self {
        Self {
            slots: vec![None; 2 + 3 * usize::from(columns.min(5))],
            armor: false,
            llama: true,
        }
    }
}
impl Container for HorseMenu {
    fn horse_armor(&self) -> Option<bool> {
        Some(self.armor)
    }
    fn is_llama_menu(&self) -> bool {
        self.llama
    }
    fn window_type(&self) -> &'static WindowType {
        &WindowType::Generic9x3
    }
    fn window_name(&self) -> &'static str {
        "Horse"
    }
    fn slot_accepts(&self, slot: usize, stack: &ItemStack) -> bool {
        match slot {
            0 => !self.llama && stack.item.registry_key == "saddle",
            1 => {
                if self.llama {
                    stack.item.registry_key.ends_with("_carpet")
                } else {
                    self.armor && stack.item.registry_key.ends_with("_horse_armor")
                }
            }
            _ => slot < self.slots.len(),
        }
    }
    fn slot_max_stack(&self, slot: usize, stack: &ItemStack) -> u8 {
        match slot {
            0 | 1 => 1,
            _ => stack.item.components.max_stack_size,
        }
    }
    fn all_slots(&mut self) -> Box<[&mut Option<ItemStack>]> {
        self.slots.iter_mut().collect()
    }
    fn all_slots_ref(&self) -> Box<[Option<&ItemStack>]> {
        self.slots.iter().map(Option::as_ref).collect()
    }
}
