use uuid::Uuid;

use crate::{Auction, Database, Island, IslandMember, IslandRole, Player};

// SQLx's PostgreSQL and SQLite drivers both accept numbered $n placeholders.
macro_rules! with_pool {
    ($database:expr, $pool:ident, $operation:expr) => {
        match $database {
            Database::Postgres($pool) => $operation,
            Database::Sqlite($pool) => $operation,
        }
    };
}

impl Database {
    /// Record a login. A delayed login update cannot overwrite the username
    /// from a newer login or move the last-seen timestamp backwards.
    pub async fn record_player(
        &self,
        uuid: Uuid,
        username: &str,
        seen_at: i64,
    ) -> Result<Player, sqlx::Error> {
        with_pool!(
            self,
            pool,
            sqlx::query_as::<_, Player>(
                "INSERT INTO players (uuid, username, created_at, last_seen)
                 VALUES ($1, $2, $3, $3)
                 ON CONFLICT (uuid) DO UPDATE SET
                    username = CASE WHEN excluded.last_seen >= players.last_seen
                                    THEN excluded.username ELSE players.username END,
                    created_at = CASE WHEN excluded.created_at < players.created_at
                                      THEN excluded.created_at ELSE players.created_at END,
                    last_seen = CASE WHEN excluded.last_seen > players.last_seen
                                     THEN excluded.last_seen ELSE players.last_seen END
                 RETURNING uuid, username, balance, created_at, last_seen"
            )
            .bind(uuid)
            .bind(username)
            .bind(seen_at)
            // Consume the statement to completion so SQLite reports errors
            // that occur while committing the write after returning its row.
            .fetch_all(pool)
            .await?
            .pop()
            .ok_or(sqlx::Error::RowNotFound)
        )
    }

    pub async fn player(&self, uuid: Uuid) -> Result<Option<Player>, sqlx::Error> {
        with_pool!(
            self,
            pool,
            sqlx::query_as::<_, Player>(
                "SELECT uuid, username, balance, created_at, last_seen FROM players WHERE uuid = $1"
            )
            .bind(uuid)
            .fetch_optional(pool)
            .await
        )
    }

    /// Create an island and its owner membership in the same transaction.
    pub async fn create_island(&self, island: &Island) -> Result<(), sqlx::Error> {
        with_pool!(self, pool, {
            let mut transaction = pool.begin().await?;
            sqlx::query(
                "INSERT INTO islands
                    (id, owner_uuid, grid_x, grid_z, size_radius, level, gen_tier,
                     spawn_x, spawn_y, spawn_z, locked)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            )
            .bind(island.id)
            .bind(island.owner_uuid)
            .bind(island.grid_x)
            .bind(island.grid_z)
            .bind(island.size_radius)
            .bind(island.level)
            .bind(island.gen_tier)
            .bind(island.spawn_x)
            .bind(island.spawn_y)
            .bind(island.spawn_z)
            .bind(island.locked)
            .execute(&mut *transaction)
            .await?;

            sqlx::query(
                "INSERT INTO island_members (island_id, player_uuid, role)
                 VALUES ($1, $2, $3)",
            )
            .bind(island.id)
            .bind(island.owner_uuid)
            .bind(IslandRole::Owner)
            .execute(&mut *transaction)
            .await?;

            transaction.commit().await
        })
    }

    pub async fn island_at(&self, grid_x: i32, grid_z: i32) -> Result<Option<Island>, sqlx::Error> {
        with_pool!(
            self,
            pool,
            sqlx::query_as::<_, Island>(
                "SELECT id, owner_uuid, grid_x, grid_z, size_radius, level, gen_tier,
                        spawn_x, spawn_y, spawn_z, locked
                 FROM islands WHERE grid_x = $1 AND grid_z = $2"
            )
            .bind(grid_x)
            .bind(grid_z)
            .fetch_optional(pool)
            .await
        )
    }

    pub async fn island_members(&self, island_id: Uuid) -> Result<Vec<IslandMember>, sqlx::Error> {
        with_pool!(
            self,
            pool,
            sqlx::query_as::<_, IslandMember>(
                "SELECT island_id, player_uuid, role
                 FROM island_members WHERE island_id = $1 ORDER BY player_uuid"
            )
            .bind(island_id)
            .fetch_all(pool)
            .await
        )
    }

    pub async fn auction(&self, id: Uuid) -> Result<Option<Auction>, sqlx::Error> {
        with_pool!(
            self,
            pool,
            sqlx::query_as::<_, Auction>(
                "SELECT id, seller_uuid, item_nbt, price, expires_at, status
                 FROM auctions WHERE id = $1"
            )
            .bind(id)
            .fetch_optional(pool)
            .await
        )
    }
}
