use crate::error::{Error, Result};
use anyhow::{Context, ensure};
use sqlx::{
    ConnectOptions, PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{sync::LazyLock, time::Duration};
use uuid::Uuid;

pub static MIGRATIONS: LazyLock<sqlx::migrate::Migrator> = LazyLock::new(|| {
    let mut migrations = sqlx::migrate!();
    // A rollback can leave compatible migrations from a newer image in place.
    migrations.set_ignore_missing(true);
    migrations
});
pub type Tx = Transaction<'static, Postgres>;

pub async fn connect(url: &str, size: u32) -> anyhow::Result<PgPool> {
    let options = url
        .parse::<PgConnectOptions>()
        .map_err(|_| anyhow::anyhow!("Invalid DATABASE_URL"))?
        .options([
            ("statement_timeout", "15000"),
            ("idle_in_transaction_session_timeout", "20000"),
            ("timezone", "UTC"),
        ])
        .disable_statement_logging();
    PgPoolOptions::new()
        .max_connections(size)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "Cannot connect to PostgreSQL. Check DATABASE_URL, TLS and credentials."
            )
        })
}

pub async fn check_role(pool: &PgPool) -> anyhow::Result<()> {
    let safe:bool=sqlx::query_scalar("SELECT NOT (rolsuper OR rolbypassrls OR rolcreaterole) AND
        NOT EXISTS (SELECT FROM pg_class WHERE oid='public.records'::regclass AND pg_has_role(relowner,'MEMBER'))
        AND row_security_active('public.records') AND row_security_active('public.accounts')
        FROM pg_roles WHERE rolname=current_user").fetch_one(pool).await.context("Check migrations and runtime role")?;
    ensure!(
        safe,
        "Unsafe DATABASE_URL role. Use a separate non-owner login with RLS enabled"
    );
    Ok(())
}

pub async fn ready(pool: &PgPool) -> Result<()> {
    let applied: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version,checksum FROM _sqlx_migrations WHERE success")
            .fetch_all(pool)
            .await?;
    if !MIGRATIONS.iter().all(|m| {
        applied
            .iter()
            .any(|(v, c)| *v == m.version && c == m.checksum.as_ref())
    }) {
        return Err(Error::internal());
    }
    Ok(())
}

pub async fn scoped(pool: &PgPool, id: Uuid) -> Result<Tx> {
    let mut tx = pool.begin().await?;
    scope(&mut tx, id).await?;
    Ok(tx)
}

pub async fn scope(tx: &mut Tx, id: Uuid) -> Result<()> {
    sqlx::query("SELECT set_config('burnout.user_id',$1,true)")
        .bind(id.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// Hold the account lock until commit. Both revision allocation and quota reservations
// must see the previous writer's committed state before making decisions.
pub async fn lock(tx: &mut Tx, id: Uuid) -> Result<i64> {
    sqlx::query_scalar("SELECT revision FROM accounts WHERE user_id=$1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(Error::signed_out)
}

pub async fn lookup(pool: &PgPool, email: &str) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar("SELECT account_for_email($1)")
        .bind(email)
        .fetch_one(pool)
        .await?)
}
