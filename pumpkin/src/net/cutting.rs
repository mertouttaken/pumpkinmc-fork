use super::{menus::var, recipes::DATA};
use crate::{entity::player::Player, server::Server};
use pumpkin_data::{
    block::Block,
    item::Item,
    screen::WindowType as W,
    tag::{RegistryKey, get_tag_values},
};
use pumpkin_inventory::{Container, OpenContainer};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::item::ItemStack;
use std::sync::LazyLock;

// Keep the client recipe list and server button indices in exactly the same order.
pub(super) static CUTS: LazyLock<Vec<(u16, ItemStack)>> = LazyLock::new(|| {
    DATA.iter()
        .filter(|r| r["type"] == "minecraft:stonecutting")
        .filter_map(|r| {
            let item = |s: &str| Item::from_registry_key(s.trim_start_matches("minecraft:"));
            let input = item(r["ingredient"].as_str()?)?;
            let out = &r["result"];
            Some((
                input.id,
                ItemStack::new(
                    out["count"].as_u64().unwrap_or(1) as u8,
                    item(out["id"].as_str()?)?,
                ),
            ))
        })
        .collect()
});
pub(super) static WIRE: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let mut wire = vec![];
    for (input, out) in CUTS.iter() {
        wire.push(2);
        var(&mut wire, usize::from(*input));
        wire.push(3);
        var(&mut wire, out.item_count.into());
        var(&mut wire, out.item.id.into());
        wire.extend([0, 0]);
    }
    wire
});
const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
fn dye(stack: &ItemStack) -> Option<u8> {
    let color = stack.item.registry_key.strip_suffix("_dye")?;
    DYES.iter().position(|&c| c == color).map(|i| i as u8)
}
fn choices(pattern: Option<&ItemStack>) -> &'static [&'static str] {
    let tag = match pattern {
        None => "minecraft:no_item_required".to_owned(),
        Some(s) => match s.item.registry_key.strip_suffix("_banner_pattern") {
            Some(name) => format!("minecraft:pattern_item/{name}"),
            None => return &[],
        },
    };
    get_tag_values(RegistryKey::BannerPattern, &tag).unwrap_or_default()
}
pub(super) fn accepts(kind: W, index: usize, stack: &ItemStack) -> bool {
    if kind == W::Stonecutter {
        return CUTS.iter().any(|(id, _)| *id == stack.item.id);
    }
    match index {
        0 => stack.item.registry_key.ends_with("_banner"),
        1 => dye(stack).is_some(),
        2 => !choices(Some(stack)).is_empty(),
        _ => false,
    }
}
#[derive(Default)]
pub(super) struct Selection {
    inputs: Vec<Option<ItemStack>>,
    index: Option<usize>,
}
impl Selection {
    pub(super) fn refresh(&mut self, menu: &mut dyn Container, button: Option<usize>) -> i16 {
        let kind = *menu.window_type();
        let slots = menu.all_slots();
        let n = slots.len() - 1;
        if self.inputs.len() != n || self.inputs.iter().zip(&slots[..n]).any(|(a, b)| a != *b) {
            self.inputs = slots[..n].iter().map(|s| (**s).clone()).collect();
            self.index = None;
        }
        let mut output = None;
        if self.inputs.iter().enumerate().all(|(i, s)| {
            s.as_ref()
                .is_none_or(|x| x.item_count > 0 && accepts(kind, i, x))
        }) && let Some(input) = self.inputs[0].as_ref()
        {
            if kind == W::Stonecutter {
                if let Some(i) = button.or(self.index)
                    && let Some((_, s)) = CUTS.iter().filter(|(id, _)| *id == input.item.id).nth(i)
                {
                    self.index = Some(i);
                    output = Some(s.clone())
                }
            } else if let Some(color) = self.inputs[1].as_ref().and_then(dye) {
                let list = choices(self.inputs[2].as_ref());
                if let Some(i) = if list.len() == 1 {
                    Some(0)
                } else {
                    button.or(self.index)
                } && let Some(name) = list.get(i)
                    && let Some(id) = pumpkin_registry::SYNCED_REGISTRIES
                        .banner_pattern
                        .get_index_of(*name)
                {
                    let mut s = input.clone();
                    s.item_count = 1;
                    s.patch.removed.retain(|&k| k != 59);
                    let layers = if let Some(j) = s.patch.added.iter().position(|x| x.0 == 59) {
                        &mut s.patch.added[j].1
                    } else {
                        s.patch.added.push((59, vec![0]));
                        &mut s.patch.added.last_mut().unwrap().1
                    };
                    if let Some(count) = layers.first_mut()
                        && *count < 6
                    {
                        *count += 1;
                        var(layers, id + 1);
                        layers.push(color);
                        self.index = Some(i);
                        output = Some(s);
                    }
                }
            }
        }
        if output.is_none() {
            self.index = None;
        }
        *slots[n] = output;
        self.index.map_or(-1, |i| i as i16)
    }
}
impl Player {
    pub(crate) async fn open_cutting(&self, server: &Server, b: &Block, pos: BlockPos) -> bool {
        let (menu, kind) = match b.name {
            "stonecutter" => (
                OpenContainer::new_empty_container::<pumpkin_inventory::Stonecutter>(
                    self.entity_id(),
                    Some(pos),
                    Some(b.clone()),
                ),
                W::Stonecutter,
            ),
            "loom" => (
                OpenContainer::new_empty_container::<pumpkin_inventory::Loom>(
                    self.entity_id(),
                    Some(pos),
                    Some(b.clone()),
                ),
                W::Loom,
            ),
            _ => return false,
        };
        let id = u64::from(server.new_container_id());
        self.world()
            .await
            .open_containers
            .write()
            .await
            .insert(id, menu);
        self.open_container.store(Some(id));
        self.open_container(server, kind).await;
        self.property(0, -1).await;
        true
    }
}
