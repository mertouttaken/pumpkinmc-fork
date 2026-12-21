use crate::{VarInt, codec::slot::Slot};
use pumpkin_data::packet::clientbound::*;
use pumpkin_macros::packet;

#[derive(serde::Serialize)]
#[packet(PLAY_SET_CURSOR_ITEM)]
pub struct CCursor(pub Slot);
#[derive(serde::Serialize)]
#[packet(PLAY_SET_PLAYER_INVENTORY)]
pub struct CInventorySlot {
    pub index: VarInt,
    pub stack: Slot,
}
#[derive(serde::Serialize)]
#[packet(PLAY_OPEN_BOOK)]
pub struct CBook(pub VarInt);
#[derive(serde::Serialize)]
#[packet(PLAY_COOLDOWN)]
pub struct CCooldown<'a> {
    pub group: &'a str,
    pub ticks: VarInt,
}
#[derive(serde::Serialize)]
#[packet(PLAY_RECIPE_BOOK_SETTINGS)]
pub struct CBookSettings {
    pub books: [(bool, bool); 4],
}
#[derive(serde::Serialize)]
#[packet(PLAY_RECIPE_BOOK_REMOVE)]
pub struct CForgetRecipe {
    pub count: VarInt,
    pub id: VarInt,
}
#[derive(serde::Serialize)]
#[packet(PLAY_RECIPE_BOOK_ADD)]
pub struct CRecipes<'a> {
    pub count: VarInt,
    pub entries: &'a [u8],
    pub replace: bool,
}
#[derive(serde::Serialize)]
#[packet(PLAY_PLACE_GHOST_RECIPE)]
pub struct CGhost<'a> {
    pub window: VarInt,
    pub display: &'a [u8],
}
#[derive(serde::Serialize)]
#[packet(PLAY_UPDATE_RECIPES)]
pub struct CRecipeInputs<'a> {
    pub count: VarInt,
    pub sets: &'a [u8],
    pub stonecutting: VarInt,
    pub cuts: &'a [u8],
}

#[derive(serde::Serialize)]
pub struct Offer {
    pub payment: VarInt,
    pub quantity: VarInt,
    pub components: VarInt,
    pub result: Slot,
    pub second_payment: Option<(VarInt, VarInt, VarInt)>,
    pub disabled: bool,
    pub uses: i32,
    pub limit: i32,
    pub xp: i32,
    pub special_price: i32,
    pub multiplier: f32,
    pub demand: i32,
}
#[derive(serde::Serialize)]
#[packet(PLAY_MERCHANT_OFFERS)]
pub struct COffers<'a> {
    pub window: VarInt,
    pub count: VarInt,
    pub offers: &'a [Offer],
    pub level: VarInt,
    pub xp: VarInt,
    pub regular: bool,
    pub restock: bool,
}
