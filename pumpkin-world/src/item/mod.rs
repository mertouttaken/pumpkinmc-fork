use pumpkin_data::item::Item;
use pumpkin_data::tag::{RegistryKey, get_tag_values};
use pumpkin_nbt::compound::NbtCompound;

mod categories;

#[derive(serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
/// Item Rarity
pub enum Rarity {
    Common,
    UnCommon,
    Rare,
    Epic,
}

/// Java 769 component patch. Payloads are delimited and validated by the slot codec.
#[derive(Clone, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ComponentPatch {
    pub added: Vec<(i32, Vec<u8>)>,
    pub removed: Vec<i32>,
}

#[derive(Clone, Debug)]
pub struct ItemStack {
    pub item_count: u8,
    pub patch: ComponentPatch,
    // TODO: Should this be a ref? all of our items are const
    pub item: Item,
}

impl PartialEq for ItemStack {
    fn eq(&self, other: &Self) -> bool {
        self.item.id == other.item.id && self.patch == other.patch
    }
}

impl ItemStack {
    pub fn new(item_count: u8, item: Item) -> Self {
        Self {
            item_count,
            item,
            patch: Default::default(),
        }
    }

    /// Determines the mining speed for a block based on tool rules.
    /// Direct matches return immediately, tagged blocks are checked separately.
    /// If no match is found, returns the tool's default mining speed or `1.0`.
    pub fn get_speed(&self, block: &str) -> f32 {
        // No tool? Use default speed
        let Some(tool) = &self.item.components.tool else {
            return 1.0;
        };

        for rule in tool.rules {
            // Skip if speed is not set
            let Some(speed) = rule.speed else {
                continue;
            };

            for entry in rule.blocks {
                if entry.eq(&block) {
                    return speed;
                }

                if entry.starts_with('#') {
                    // Check if block is in the tag group
                    if let Some(blocks) =
                        get_tag_values(RegistryKey::Block, entry.strip_prefix('#').unwrap())
                    {
                        if blocks.iter().any(|s| *s == block) {
                            return speed;
                        }
                    }
                }
            }
        }
        // Return default mining speed if no match is found
        tool.default_mining_speed.unwrap_or(1.0)
    }

    /// Determines if a tool is valid for block drops based on tool rules.
    /// Direct matches return immediately, while tagged blocks are checked separately.
    pub fn is_correct_for_drops(&self, block: &str) -> bool {
        // Return false if no tool component exists
        let Some(tool) = &self.item.components.tool else {
            return false;
        };

        for rule in tool.rules {
            // Skip rules without a drop condition
            let Some(correct_for_drops) = rule.correct_for_drops else {
                continue;
            };

            for entry in rule.blocks {
                if entry.eq(&block) {
                    return correct_for_drops;
                }

                if entry.starts_with('#') {
                    // Check if block exists within the tag group
                    if let Some(blocks) =
                        get_tag_values(RegistryKey::Block, entry.strip_prefix('#').unwrap())
                    {
                        if blocks.iter().any(|s| *s == block) {
                            return correct_for_drops;
                        }
                    }
                }
            }
        }
        false
    }

    pub fn write_item_stack(&self, compound: &mut NbtCompound) {
        // Minecraft 1.21.4 uses "id" as string with namespaced ID (minecraft:diamond_sword)
        compound.put_string("id", format!("minecraft:{}", self.item.registry_key));
        compound.put_int("count", self.item_count as i32);

        // Create a tag compound for additional data
        let mut tag = NbtCompound::new();
        use pumpkin_nbt::tag::NbtTag;
        for (id, payload) in &self.patch.added {
            let bytes = payload.iter().map(|b| i32::from(*b)).collect();
            tag.put(&format!("pumpkin:769/{id}"), NbtTag::IntArray(bytes));
        }
        if !self.patch.removed.is_empty() {
            tag.put(
                "pumpkin:769/removed",
                NbtTag::IntArray(self.patch.removed.clone().into_boxed_slice()),
            );
        }

        // Store custom data like enchantments, display name, etc. would go here
        compound.put_component("components", tag);
    }

    pub fn read_item_stack(compound: &NbtCompound) -> Option<Self> {
        // Get ID, which is a string like "minecraft:diamond_sword"
        let full_id = compound.get_string("id")?;

        // Remove the "minecraft:" prefix if present
        let registry_key = full_id.strip_prefix("minecraft:").unwrap_or(full_id);

        // Try to get item by registry key
        let item = Item::from_registry_key(registry_key)?;

        let count = compound.get_int("count")? as u8;

        // Create the item stack
        let mut item_stack = Self::new(count, item);
        if let Some(tag) = compound.get_compound("components") {
            for id in 0..=66 {
                if let Some(bytes) = tag.get_int_array(&format!("pumpkin:769/{id}")) {
                    item_stack
                        .patch
                        .added
                        .push((id, bytes.iter().map(|b| *b as u8).collect()));
                }
            }
            item_stack.patch.removed = tag
                .get_int_array("pumpkin:769/removed")
                .unwrap_or_default()
                .to_vec();
        }

        Some(item_stack)
    }
}
