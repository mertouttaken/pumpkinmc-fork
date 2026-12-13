use super::player::PlayerEvent;
use crate::entity::player::Player;
use pumpkin_macros::{Event, cancellable};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::item::ItemStack;
use std::sync::Arc;
macro_rules! action{
 ($name:ident,$($field:ident:$ty:ty),* )=>{
 #[cancellable] #[derive(Event,Clone)]
 pub struct $name{pub player:Arc<Player>,$(pub $field:$ty),*}
 impl PlayerEvent for $name{fn get_player(&self)->&Arc<Player>{&self.player}}
 };
}
macro_rules! notice{
 ($name:ident,$($field:ident:$ty:ty),* )=>{
 #[derive(Event,Clone)]
 pub struct $name{pub player:Arc<Player>,$(pub $field:$ty),*}
 impl PlayerEvent for $name{fn get_player(&self)->&Arc<Player>{&self.player}}
 };
}
action!(PlayerInteractEvent,hand:i32,block:Option<BlockPos>,face:Option<i32>);
action!(PlayerInteractEntityEvent,entity_id:i32,hand:i32);
action!(PlayerInteractAtEntityEvent,entity_id:i32,hand:i32,point:Vector3<f32>);
action!(PlayerAnimationEvent,hand:i32);
action!(PlayerItemHeldEvent,previous:usize,next:usize);
action!(PlayerToggleSneakEvent,sneaking:bool);
action!(PlayerToggleSprintEvent,sprinting:bool);
action!(PlayerToggleFlightEvent,flying:bool);
action!(PlayerDropItemEvent,whole_stack:bool);
action!(PlayerSwapHandItemsEvent,main:Option<ItemStack>,off:Option<ItemStack>);
action!(PlayerCommandPreprocessEvent,command:String);
action!(InventoryClickEvent,window:i32,slot:i16,button:i8);
action!(SignChangeEvent,location:BlockPos,front:bool,lines:[String;4]);
action!(RidableMoveEvent,vehicle:i32,from:Vector3<f64>,to:Vector3<f64>);
action!(RidableSpacebarEvent,vehicle:i32);
action!(PlayerRecipeBookSettingsChangeEvent,book:i32,open:bool,filter:bool);
notice!(InventoryCloseEvent,window:i32);
notice!(PlayerInputEvent,previous:u8,input:u8);
notice!(PlayerLocaleChangeEvent,locale:String);
notice!(PlayerResourcePackStatusEvent,pack:uuid::Uuid,status:i32);
notice!(PlayerPluginMessageEvent,channel:String,data:bytes::Bytes);
notice!(PlayerRegisterChannelEvent,channel:String);
notice!(PlayerUnregisterChannelEvent,channel:String);
notice!(PlayerClientTickEndEvent,);
notice!(RecipeBookSeenEvent,recipe:i32);
notice!(PlayerPongEvent,id:i32);
notice!(PlayerBoatPaddleEvent,left:bool,right:bool);
#[cancellable]
#[derive(Event, Clone)]
pub struct InventoryMoveItemEvent {
    pub source: BlockPos,
    pub destination: BlockPos,
    pub item: ItemStack,
    pub amount: usize,
    pub pushing: bool,
}
#[cancellable]
#[derive(Event, Clone)]
pub struct PreEntityExplodeEvent {
    pub entity_id: i32,
    pub position: Vector3<f64>,
    pub power: f32,
}

#[cancellable]
#[derive(Event, Clone)]
pub struct PlayerSetSpawnerTypeWithEggEvent {
    pub player_id: uuid::Uuid,
    pub position: BlockPos,
    pub kind: &'static str,
}
#[cancellable]
#[derive(Event, Clone)]
pub struct SpawnerSpawnEvent {
    pub spawner: BlockPos,
    pub position: Vector3<f64>,
    pub kind: &'static str,
}
