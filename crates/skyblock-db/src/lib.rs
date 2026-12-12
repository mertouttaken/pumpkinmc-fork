//! Asynchronous storage for Pumpkin Skyblock.
//!
//! Open a dedicated database at startup and share the pool across Tokio tasks.
//! From a synchronous Pumpkin hook, clone the pool and submit the query with
//! the server's Tokio handle (`server.runtime.spawn(...)`). Return immediately
//! and apply results received over a channel or through synchronized state.

mod models;
mod repository;

use std::{num::NonZeroU32, path::Path, time::Duration};

use sqlx::{
    Connection, PgConnection, PgPool, SqliteConnection, SqlitePool,
    migrate::Migrator,
    postgres::{PgConnectOptions, PgPoolOptions},
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use thiserror::Error;
use tokio::time::{Instant, sleep};

pub use models::{
    Auction, AuctionStatus, AuditTransaction, Island, IslandMember, IslandRole, Player,
};

static POSTGRES_MIGRATOR: Migrator = sqlx::migrate!("./migrations/postgres");
static SQLITE_MIGRATOR: Migrator = sqlx::migrate!("./migrations/sqlite");
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(10);
const SQLITE_BUSY: i32 = 5;
const SQLITE_PRIMARY_RESULT_MASK: i32 = 0xff;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Skyblock database operation failed")]
    Sql(#[from] sqlx::Error),
    #[error("Skyblock database migration failed")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("Skyblock requires SQLite WAL mode, but the database returned {0}")]
    SqliteWalUnavailable(String),
}

/// A shared pool. Each variant exposes the `SQLx` transaction API for operations
/// that need to update several records together.
#[derive(Clone, Debug)]
pub enum Database {
    Postgres(PgPool),
    Sqlite(SqlitePool),
}

impl Database {
    /// Connect to a dedicated PostgreSQL database and apply pending migrations.
    /// Connection and TLS parameters are supplied by the caller.
    pub async fn connect_postgres(
        options: PgConnectOptions,
        max_connections: NonZeroU32,
    ) -> Result<Self, Error> {
        // SQLx uses a session advisory lock for migrations. Cancellation drops
        // this dedicated client connection without returning it to a pool.
        let mut bootstrap = PgConnection::connect_with(&options).await?;
        POSTGRES_MIGRATOR.run(&mut bootstrap).await?;
        bootstrap.close().await?;

        let pool = PgPoolOptions::new()
            .max_connections(max_connections.get())
            .connect_with(options)
            .await?;
        Ok(Self::Postgres(pool))
    }

    /// Open a file-backed SQLite database with WAL and foreign-key enforcement.
    pub async fn connect_sqlite(path: &Path) -> Result<Self, Error> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true)
            .busy_timeout(SQLITE_BUSY_TIMEOUT);

        let mut bootstrap = open_sqlite_in_wal(options.clone()).await?;
        let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&mut bootstrap)
            .await?;
        if journal != "wal" {
            return Err(Error::SqliteWalUnavailable(journal));
        }

        // SQLx's SQLite migrator does not acquire a lock. Take the write
        // reservation before reading migration history so concurrent openers
        // cannot run the same migration, and keep it until the changes commit.
        let mut migration = bootstrap.begin_with("BEGIN IMMEDIATE").await?;
        SQLITE_MIGRATOR.run(&mut *migration).await?;
        migration.commit().await?;
        bootstrap.close().await?;

        // WAL persists in the file. Pooled connections can open without
        // asking SQLite to change journal mode again.
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(15))
            .connect_with(options.create_if_missing(false))
            .await?;
        Ok(Self::Sqlite(pool))
    }

    /// Close the shared pool after outstanding operations return their connections.
    pub async fn close(&self) {
        match self {
            Self::Postgres(pool) => pool.close().await,
            Self::Sqlite(pool) => pool.close().await,
        }
    }
}

async fn open_sqlite_in_wal(
    options: SqliteConnectOptions,
) -> Result<SqliteConnection, sqlx::Error> {
    let options = options.journal_mode(SqliteJournalMode::Wal);
    let deadline = Instant::now() + SQLITE_BUSY_TIMEOUT;
    loop {
        match SqliteConnection::connect_with(&options).await {
            // SQLite may return SQLITE_BUSY immediately while another opener
            // is changing the journal mode, even with a busy timeout set.
            Err(sqlx::Error::Database(error))
                if Instant::now() < deadline
                    && error
                        .code()
                        .and_then(|code| code.parse::<i32>().ok())
                        .is_some_and(|code| code & SQLITE_PRIMARY_RESULT_MASK == SQLITE_BUSY) =>
            {
                sleep(Duration::from_millis(25)).await;
            }
            result => return result,
        }
    }
}
