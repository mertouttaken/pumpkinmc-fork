use sqlx::{FromRow, Type};
use uuid::Uuid;

/// Timestamps in Skyblock records are Unix milliseconds. Currency uses
/// integer units so balances and prices can be compared and updated exactly.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Player {
    pub uuid: Uuid,
    pub username: String,
    pub balance: i64,
    pub created_at: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct Island {
    pub id: Uuid,
    pub owner_uuid: Uuid,
    pub grid_x: i32,
    pub grid_z: i32,
    pub size_radius: i32,
    pub level: i64,
    pub gen_tier: i32,
    pub spawn_x: f64,
    pub spawn_y: f64,
    pub spawn_z: f64,
    pub locked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Type)]
#[sqlx(type_name = "text", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IslandRole {
    Owner,
    CoOwner,
    Member,
    Coop,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct IslandMember {
    pub island_id: Uuid,
    pub player_uuid: Uuid,
    pub role: IslandRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Type)]
#[sqlx(type_name = "text", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuctionStatus {
    Active,
    Sold,
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Auction {
    pub id: Uuid,
    pub seller_uuid: Uuid,
    pub item_nbt: Vec<u8>,
    pub price: i64,
    pub expires_at: i64,
    pub status: AuctionStatus,
}

/// A missing participant represents the system issuing or removing currency.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct AuditTransaction {
    pub id: Uuid,
    pub from_uuid: Option<Uuid>,
    pub to_uuid: Option<Uuid>,
    pub amount: i64,
    pub reason: String,
    pub created_at: i64,
}
