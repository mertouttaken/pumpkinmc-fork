use crate::container_click::MouseDragType;
use crate::{Container, InventoryError};
use pumpkin_world::item::ItemStack;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
#[derive(Debug, Default)]
pub struct DragHandler(RwLock<HashMap<u64, Arc<Mutex<Drag>>>>);

impl DragHandler {
    pub fn new() -> Self {
        Self(RwLock::new(HashMap::new()))
    }
    pub async fn cancel(&self, player: i32) {
        self.0.write().await.remove(&(player as u64));
    }
    pub async fn new_drag(
        &self,
        container_id: u64,
        player: i32,
        drag_type: MouseDragType,
    ) -> Result<(), InventoryError> {
        let drag = Drag {
            player,
            drag_type,
            slots: vec![],
        };
        let mut drags = self.0.write().await;
        drags.insert(container_id, Arc::new(Mutex::new(drag)));
        Ok(())
    }

    pub async fn add_slot(
        &self,
        container_id: u64,
        player: i32,
        slot: usize,
    ) -> Result<(), InventoryError> {
        let drags = self.0.read().await;
        match drags.get(&container_id) {
            Some(drag) => {
                let mut drag = drag.lock().await;
                if drag.player != player {
                    Err(InventoryError::MultiplePlayersDragging)?
                }
                if !drag.slots.contains(&slot) {
                    drag.slots.push(slot);
                }
            }
            None => Err(InventoryError::OutOfOrderDragging)?,
        }
        Ok(())
    }

    pub async fn apply_drag<T: Container>(
        &self,
        maybe_carried_item: &mut Option<ItemStack>,
        container: &mut T,
        container_id: &u64,
        player: i32,
        creative: bool,
    ) -> Result<(), InventoryError> {
        // The Minecraft client does still send dragging packets when not carrying an item!
        if maybe_carried_item.is_none() {
            self.cancel(player).await;
            return Ok(());
        }

        let mut drags = self.0.write().await;
        let Some((_, drag)) = drags.remove_entry(container_id) else {
            Err(InventoryError::OutOfOrderDragging)?
        };
        drop(drags);
        let drag = drag.lock().await;

        if player != drag.player {
            Err(InventoryError::MultiplePlayersDragging)?
        }
        // A mode change can occur between the start and end packets.
        if drag.drag_type == MouseDragType::Middle && !creative {
            return Ok(());
        }
        let disabled = container.disabled_slots();
        let Some(carried_item) = maybe_carried_item else {
            return Ok(());
        };
        let max = carried_item.item.components.max_stack_size;
        let accepted: Vec<(usize, u8)> = drag
            .slots
            .iter()
            .copied()
            .filter(|&i| {
                (i >= 9 || disabled & (1 << i) == 0) && container.slot_accepts(i, carried_item)
            })
            .map(|i| (i, container.slot_max_stack(i, carried_item)))
            .collect();
        let slots = container.all_slots();
        let valid: Vec<(usize, u8)> = accepted
            .into_iter()
            .filter(|&(i, slot_max)| {
                slots.get(i).is_some_and(|s| {
                    s.as_ref()
                        .is_none_or(|v| v == carried_item && v.item_count < slot_max)
                })
            })
            .collect();
        if valid.is_empty() {
            return Ok(());
        }
        let amount = match drag.drag_type {
            MouseDragType::Middle => max,
            MouseDragType::Right => 1,
            MouseDragType::Left => (usize::from(carried_item.item_count) / valid.len()) as u8,
        };
        if amount == 0 {
            return Ok(());
        }
        for (i, slot_max) in valid {
            let target = slots[i].get_or_insert_with(|| ItemStack {
                item_count: 0,
                ..carried_item.clone()
            });
            if drag.drag_type == MouseDragType::Middle {
                target.item_count = slot_max;
                continue;
            }
            let moved = amount
                .min(carried_item.item_count)
                .min(slot_max - target.item_count);
            target.item_count += moved;
            carried_item.item_count -= moved;
            if carried_item.item_count == 0 {
                *maybe_carried_item = None;
                break;
            }
        }
        Ok(())
    }
}
#[derive(Debug)]
struct Drag {
    player: i32,
    drag_type: MouseDragType,
    slots: Vec<usize>,
}
