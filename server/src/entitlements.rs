//! Invoke apply only after authenticating the billing event and resolving the
//! provider customer to an internal user. The CLI uses the migration role.
use crate::db::{self, Tx};
use burnout_api::Entitlement;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

pub enum Event {
    Grant(Option<DateTime<Utc>>),
    Extend(DateTime<Utc>),
    Revoke,
}

pub async fn apply(
    pool: &PgPool,
    id: Uuid,
    source: &str,
    reference: &str,
    event: Event,
) -> anyhow::Result<()> {
    let mut tx = db::scoped(pool, id)
        .await
        .map_err(|_| anyhow::anyhow!("Cannot open billing transaction"))?;
    db::lock(&mut tx, id)
        .await
        .map_err(|_| anyhow::anyhow!("Account unavailable"))?;
    let result = sqlx::query(
        "INSERT INTO entitlement_events(user_id,source,external_ref) VALUES ($1,$2,$3)
        ON CONFLICT(source,external_ref) DO NOTHING",
    )
    .bind(id)
    .bind(source)
    .bind(reference)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(());
    }
    match event {
        Event::Revoke => {
            sqlx::query(
                "DELETE FROM entitlements WHERE user_id=$1 AND feature='estimates' AND source=$2",
            )
            .bind(id)
            .bind(source)
            .execute(&mut *tx)
            .await?;
        }
        Event::Grant(_) | Event::Extend(_) => {
            let until = match event {
                Event::Grant(t) => t,
                Event::Extend(t) => Some(t),
                _ => unreachable!(),
            };
            sqlx::query("INSERT INTO entitlements(user_id,feature,source,expires_at) VALUES($1,'estimates',$2,$3)
                ON CONFLICT(user_id,feature,source) DO UPDATE SET expires_at=excluded.expires_at
                WHERE NOT $4 OR entitlements.expires_at < excluded.expires_at")
                .bind(id).bind(source).bind(until).bind(matches!(event,Event::Extend(_))).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub async fn active(tx: &mut Tx, id: Uuid) -> crate::error::Result<Vec<Entitlement>> {
    let rows: Vec<(String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT feature,
        CASE WHEN bool_and(expires_at IS NOT NULL) THEN max(expires_at) END FROM entitlements
        WHERE user_id=$1 AND (expires_at IS NULL OR expires_at>now()) GROUP BY feature",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(feature, t)| Entitlement {
            feature,
            expires_at: t.map(|v| v.to_rfc3339()),
        })
        .collect())
}
