use std::{error::Error, num::NonZeroU32, str::FromStr};

use skyblock_db::{Auction, AuctionStatus, AuditTransaction, Database, Island, IslandRole};
use sqlx::{error::DatabaseError, postgres::PgConnectOptions};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

macro_rules! with_pool {
    ($database:expr, $pool:ident, $code:block) => {
        match $database {
            Database::Postgres($pool) => $code,
            Database::Sqlite($pool) => $code,
        }
    };
}

async fn exercise_records(database: &Database) -> TestResult {
    let owner = Uuid::new_v4();
    assert!(database.player(owner).await?.is_none());
    let first_login = database.record_player(owner, "Original", 2_000).await?;
    assert_eq!(first_login.balance, 0);
    let login = database.record_player(owner, "Renamed", 3_000).await?;
    let stale_login = database.record_player(owner, "Earlier", 1_000).await?;
    assert_eq!(login.username, "Renamed");
    assert_eq!(stale_login.username, "Renamed");
    assert_eq!(stale_login.created_at, 1_000);
    assert_eq!(stale_login.last_seen, 3_000);
    assert_eq!(database.player(owner).await?, Some(stale_login));

    let grid_x = i32::from_le_bytes([
        owner.as_bytes()[0],
        owner.as_bytes()[1],
        owner.as_bytes()[2],
        owner.as_bytes()[3],
    ]);
    let island = Island {
        id: Uuid::new_v4(),
        owner_uuid: owner,
        grid_x,
        grid_z: -3,
        size_radius: 32,
        level: 10,
        gen_tier: 2,
        spawn_x: 0.5,
        spawn_y: 64.0,
        spawn_z: -0.5,
        locked: true,
    };
    database.create_island(&island).await?;
    assert_eq!(database.island_at(grid_x, -3).await?, Some(island.clone()));
    let members = database.island_members(island.id).await?;
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].player_uuid, owner);
    assert_eq!(members[0].role, IslandRole::Owner);
    exercise_owner_constraints(database, &island).await?;

    let conflict = Island {
        id: Uuid::new_v4(),
        ..island
    };
    assert!(database.create_island(&conflict).await.is_err_and(|error| {
        error
            .as_database_error()
            .is_some_and(DatabaseError::is_unique_violation)
    }));
    assert!(database.island_members(conflict.id).await?.is_empty());

    exercise_economy_schema(database, owner).await
}

async fn exercise_owner_constraints(database: &Database, island: &Island) -> TestResult {
    let other_player = Uuid::new_v4();
    database.record_player(other_player, "Visitor", 1).await?;
    with_pool!(database, pool, {
        let mismatch = sqlx::query("UPDATE islands SET owner_uuid = $1 WHERE id = $2")
            .bind(other_player)
            .bind(island.id)
            .execute(pool)
            .await;
        assert!(mismatch.is_err_and(|error| {
            error
                .as_database_error()
                .is_some_and(DatabaseError::is_foreign_key_violation)
        }));
        let removal = sqlx::query("DELETE FROM island_members WHERE island_id = $1")
            .bind(island.id)
            .execute(pool)
            .await;
        assert!(removal.is_err_and(|error| {
            error
                .as_database_error()
                .is_some_and(DatabaseError::is_foreign_key_violation)
        }));
    });
    assert_eq!(
        database
            .island_at(island.grid_x, island.grid_z)
            .await?
            .as_ref(),
        Some(island)
    );
    assert_eq!(database.island_members(island.id).await?.len(), 1);
    Ok(())
}

async fn exercise_economy_schema(database: &Database, owner: Uuid) -> TestResult {
    let auction = Auction {
        id: Uuid::new_v4(),
        seller_uuid: owner,
        item_nbt: vec![0x0a, 0, 0x80, 0xff],
        price: 300,
        expires_at: 8_000,
        status: AuctionStatus::Active,
    };
    let transaction = AuditTransaction {
        id: Uuid::new_v4(),
        from_uuid: None,
        to_uuid: Some(owner),
        amount: 25,
        reason: "migration test".to_owned(),
        created_at: 4_000,
    };

    with_pool!(database, pool, {
        sqlx::query(
            "INSERT INTO auctions (id, seller_uuid, item_nbt, price, expires_at, status)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(auction.id)
        .bind(auction.seller_uuid)
        .bind(&auction.item_nbt)
        .bind(auction.price)
        .bind(auction.expires_at)
        .bind(auction.status)
        .execute(pool)
        .await?;

        let foreign_key_error = sqlx::query(
            "INSERT INTO auctions (id, seller_uuid, item_nbt, price, expires_at, status)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .bind(&auction.item_nbt)
        .bind(auction.price)
        .bind(auction.expires_at)
        .bind(auction.status)
        .execute(pool)
        .await;
        assert!(foreign_key_error.is_err_and(|error| {
            error
                .as_database_error()
                .is_some_and(DatabaseError::is_foreign_key_violation)
        }));

        sqlx::query(
            "INSERT INTO audit_transactions (id, from_uuid, to_uuid, amount, reason, created_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(transaction.id)
        .bind(transaction.from_uuid)
        .bind(transaction.to_uuid)
        .bind(transaction.amount)
        .bind(&transaction.reason)
        .bind(transaction.created_at)
        .execute(pool)
        .await?;

        let stored = sqlx::query_as::<_, AuditTransaction>(
            "SELECT id, from_uuid, to_uuid, amount, reason, created_at
             FROM audit_transactions WHERE id = $1",
        )
        .bind(transaction.id)
        .fetch_one(pool)
        .await?;
        assert_eq!(stored, transaction);
    });

    assert_eq!(database.auction(auction.id).await?, Some(auction));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sqlite_migrates_concurrently_and_preserves_rows_in_wal() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("skyblock.db");
    let (database, second) = tokio::try_join!(
        Database::connect_sqlite(&path),
        Database::connect_sqlite(&path),
    )?;
    let Database::Sqlite(pool) = &database else {
        return Err("expected a SQLite pool".into());
    };
    let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(pool)
        .await?;
    assert_eq!(journal, "wal");
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await?;
    assert_eq!(applied, 1);

    exercise_records(&database).await?;

    let player_id = Uuid::new_v4();
    let player = second.record_player(player_id, "Persistent", 42).await?;
    second.close().await;
    database.close().await;

    let reopened = Database::connect_sqlite(&path).await?;
    assert_eq!(reopened.player(player_id).await?, Some(player));
    reopened.close().await;
    directory.close()?;
    Ok(())
}

#[tokio::test]
async fn sqlite_rolls_back_island_when_owner_membership_insert_fails() -> TestResult {
    let directory = tempfile::tempdir()?;
    let database = Database::connect_sqlite(&directory.path().join("rollback.db")).await?;
    let Database::Sqlite(pool) = &database else {
        return Err("expected a SQLite pool".into());
    };
    let owner = Uuid::new_v4();
    database.record_player(owner, "Owner", 1).await?;
    sqlx::query(
        "CREATE TRIGGER reject_owner BEFORE INSERT ON island_members
         WHEN NEW.role = 'OWNER'
         BEGIN SELECT RAISE(ABORT, 'test rejects owner membership'); END",
    )
    .execute(pool)
    .await?;
    let island = Island {
        id: Uuid::new_v4(),
        owner_uuid: owner,
        grid_x: 0,
        grid_z: 0,
        size_radius: 32,
        level: 0,
        gen_tier: 0,
        spawn_x: 0.5,
        spawn_y: 64.0,
        spawn_z: 0.5,
        locked: false,
    };
    assert!(database.create_island(&island).await.is_err_and(|error| {
        error
            .as_database_error()
            .is_some_and(|error| error.message() == "test rejects owner membership")
    }));
    assert!(database.island_at(0, 0).await?.is_none());
    assert!(database.island_members(island.id).await?.is_empty());
    database.close().await;
    directory.close()?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires SKYBLOCK_TEST_POSTGRES_URL pointing at a dedicated test database"]
async fn postgres_migrates_concurrently_and_persists_records() -> TestResult {
    let url = std::env::var("SKYBLOCK_TEST_POSTGRES_URL")?;
    let options = PgConnectOptions::from_str(&url)?;
    let max_connections = NonZeroU32::new(4).ok_or("invalid test pool size")?;
    let (database, second) = tokio::try_join!(
        Database::connect_postgres(options.clone(), max_connections),
        Database::connect_postgres(options, max_connections),
    )?;
    exercise_records(&database).await?;
    let player_id = Uuid::new_v4();
    let player = database.record_player(player_id, "Shared", 42).await?;
    database.close().await;
    assert_eq!(second.player(player_id).await?, Some(player));
    second.close().await;
    Ok(())
}

#[tokio::test]
async fn sqlite_reports_errors_at_the_end_of_a_login_write() -> TestResult {
    let directory = tempfile::tempdir()?;
    let database = Database::connect_sqlite(&directory.path().join("login.db")).await?;
    let Database::Sqlite(pool) = &database else {
        return Err("expected a SQLite pool".into());
    };
    sqlx::raw_sql(
        "CREATE TABLE test_login_references (
            player_uuid BLOB REFERENCES players (uuid) DEFERRABLE INITIALLY DEFERRED
         );
         CREATE TRIGGER reject_login AFTER INSERT ON players
         BEGIN INSERT INTO test_login_references VALUES (zeroblob(16)); END;",
    )
    .execute(pool)
    .await?;

    let player = Uuid::new_v4();
    assert!(
        database
            .record_player(player, "Rejected", 1)
            .await
            .is_err_and(|error| {
                error
                    .as_database_error()
                    .is_some_and(DatabaseError::is_foreign_key_violation)
            })
    );
    assert!(database.player(player).await?.is_none());
    database.close().await;
    directory.close()?;
    Ok(())
}
