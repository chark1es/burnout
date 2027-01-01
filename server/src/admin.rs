//! Support tools for the Discord bot: find an account, give it access and change
//! its daily limit. Mounted only with ADMIN_API_TOKEN, never used by the app.
use crate::{
    App, Body, auth,
    error::{Error, Result},
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Request, State},
    middleware::{self, Next},
    response::Response,
    routing::post,
};
use burnout_api::ErrorCode::*;
use chrono::{DateTime, Days, Months, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::net::SocketAddr;
use uuid::Uuid;

const MAX_DAYS: u32 = 3650;

pub fn router(app: &App) -> Router<App> {
    Router::new()
        .route("/admin/users/search", post(search))
        .route("/admin/users/get", post(get))
        .route("/admin/users/pro", post(pro))
        .route("/admin/users/extend", post(extend))
        .route("/admin/users/limit", post(limit))
        .route_layer(middleware::from_fn_with_state(app.clone(), authorize))
}

async fn authorize(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Result<Response> {
    let ip = auth::address(req.headers(), peer.ip(), app.cfg.proxies)?;
    auth::rate(&app.db, "admin", &ip.to_string(), 300, 60).await?;
    if !auth::bearer(req.headers(), app.cfg.admin_token.as_deref()) {
        return Err(Error(Forbidden, "Invalid admin token.", None));
    }
    Ok(next.run(req).await)
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    email: String,
    first_name: String,
    last_name: String,
    granted: bool,
    grant_until: Option<DateTime<Utc>>,
    other_access: bool,
    daily: Option<i32>,
    used: i64,
}

#[derive(Serialize)]
struct Account {
    id: Uuid,
    email: String,
    name: String,
    /// Access from any source.
    pro: bool,
    /// From an admin grant alone. `expires_at` is null for lifetime.
    lifetime: bool,
    expires_at: Option<DateTime<Utc>>,
    /// Access that does not come from an admin grant, such as a purchase.
    paid: bool,
    used: i64,
    limit: u32,
    custom_limit: bool,
}

#[derive(Serialize)]
pub struct Found {
    user: Account,
}
#[derive(Serialize)]
pub struct Matches {
    users: Vec<Account>,
}

async fn accounts(app: &App, id: Option<Uuid>, search: &str, most: i32) -> Result<Vec<Account>> {
    let rows: Vec<Row> = sqlx::query_as("SELECT * FROM admin_accounts($1,$2,$3)")
        .bind(id)
        .bind(search)
        .bind(most)
        .fetch_all(&app.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| Account {
            id: r.id,
            email: r.email,
            name: format!("{} {}", r.first_name, r.last_name).trim().into(),
            pro: r.granted || r.other_access,
            lifetime: r.granted && r.grant_until.is_none(),
            expires_at: r.grant_until,
            paid: r.other_access,
            used: r.used,
            limit: r.daily.map_or(app.cfg.limit, |n| n as u32),
            custom_limit: r.daily.is_some(),
        })
        .collect())
}
async fn found(app: &App, id: Uuid) -> Result<Json<Found>> {
    let user = accounts(app, Some(id), "", 1).await?.pop().ok_or(Error(
        NotFound,
        "No such account.",
        None,
    ))?;
    Ok(Json(Found { user }))
}

#[derive(Deserialize)]
pub struct Search {
    search: String,
    limit: Option<i32>,
}
async fn search(State(app): State<App>, Body(input): Body<Search>) -> Result<Json<Matches>> {
    let text = input.search.trim();
    // PostgreSQL text cannot hold NUL.
    if text.len() > 254 || text.contains('\0') {
        return Err(Error::invalid());
    }
    let most = input.limit.unwrap_or(25).clamp(1, 25);
    Ok(Json(Matches {
        users: accounts(&app, None, text, most).await?,
    }))
}

#[derive(Deserialize)]
pub struct One {
    id: Uuid,
}
async fn get(State(app): State<App>, Body(input): Body<One>) -> Result<Json<Found>> {
    found(&app, input.id).await
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Unit {
    Minutes,
    Hours,
    Days,
    Weeks,
    Months,
    Years,
}
#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
enum Mode {
    Timed { amount: u32, unit: Unit },
    Lifetime,
    Clear,
}
#[derive(Deserialize)]
pub struct Pro {
    id: Uuid,
    #[serde(flatten)]
    mode: Mode,
}

/// Calendar months and years clamp to the last day of the month. Ten years at most.
fn until(now: DateTime<Utc>, amount: u32, unit: Unit) -> Option<DateTime<Utc>> {
    let n = i64::from(amount);
    let end = match unit {
        Unit::Minutes => now.checked_add_signed(TimeDelta::try_minutes(n)?),
        Unit::Hours => now.checked_add_signed(TimeDelta::try_hours(n)?),
        Unit::Days => now.checked_add_days(Days::new(amount.into())),
        Unit::Weeks => now.checked_add_days(Days::new(u64::from(amount) * 7)),
        Unit::Months => now.checked_add_months(Months::new(amount)),
        Unit::Years => now.checked_add_months(Months::new(amount.checked_mul(12)?)),
    }?;
    (amount > 0 && end <= now.checked_add_months(Months::new(120))?).then_some(end)
}

async fn grant(db: &PgPool, id: Uuid, until: Option<DateTime<Utc>>) -> Result<()> {
    sqlx::query("SELECT admin_grant($1,$2)")
        .bind(id)
        .bind(until)
        .execute(db)
        .await?;
    Ok(())
}
async fn pro(State(app): State<App>, Body(input): Body<Pro>) -> Result<Json<Found>> {
    match input.mode {
        Mode::Timed { amount, unit } => {
            let end = until(Utc::now(), amount, unit).ok_or(Error(
                InvalidRequest,
                "Choose a duration of up to 10 years.",
                None,
            ))?;
            grant(&app.db, input.id, Some(end)).await?
        }
        Mode::Lifetime => grant(&app.db, input.id, None).await?,
        Mode::Clear => {
            sqlx::query("SELECT admin_clear($1)")
                .bind(input.id)
                .execute(&app.db)
                .await?;
        }
    }
    found(&app, input.id).await
}

/// Exactly one of `id` and `all`, so a missing ID never extends everyone.
#[derive(Deserialize)]
pub struct Extend {
    id: Option<Uuid>,
    #[serde(default)]
    all: bool,
    days: u32,
}
#[derive(Serialize)]
pub struct Extended {
    count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<Account>,
}
async fn extend(State(app): State<App>, Body(input): Body<Extend>) -> Result<Json<Extended>> {
    if input.all == input.id.is_some() || !(1..=MAX_DAYS).contains(&input.days) {
        return Err(Error::invalid());
    }
    if let Some(id) = input.id {
        let _exists = found(&app, id).await?;
    }
    let count: i64 = sqlx::query_scalar("SELECT admin_extend($1,$2)")
        .bind(input.id)
        .bind(input.days as i32)
        .fetch_one(&app.db)
        .await?;
    let user = match input.id {
        Some(_) if count == 0 => {
            return Err(Error(
                InvalidRequest,
                "This account has no active timed grant to extend.",
                None,
            ));
        }
        Some(id) => Some(found(&app, id).await?.0.user),
        None => None,
    };
    Ok(Json(Extended { count, user }))
}

/// Omit `limit` to return the account to the common limit.
#[derive(Deserialize)]
pub struct Limit {
    id: Uuid,
    limit: Option<u32>,
}
async fn limit(State(app): State<App>, Body(input): Body<Limit>) -> Result<Json<Found>> {
    if input.limit.is_some_and(|n| !(1..=10000).contains(&n)) {
        return Err(Error::invalid());
    }
    sqlx::query("SELECT admin_limit($1,$2)")
        .bind(input.id)
        .bind(input.limit.map(|n| n as i32))
        .execute(&app.db)
        .await?;
    found(&app, input.id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_follow_the_utc_calendar_up_to_ten_years() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let now = at("2028-01-31T12:00:00Z");
        for (amount, unit, end) in [
            (90, Unit::Minutes, "2028-01-31T13:30:00Z"),
            (36, Unit::Hours, "2028-02-02T00:00:00Z"),
            (1, Unit::Days, "2028-02-01T12:00:00Z"),
            (2, Unit::Weeks, "2028-02-14T12:00:00Z"),
            (1, Unit::Months, "2028-02-29T12:00:00Z"),
            (10, Unit::Years, "2038-01-31T12:00:00Z"),
        ] {
            assert_eq!(until(now, amount, unit), Some(at(end)));
        }
        for (amount, unit) in [
            (0, Unit::Days),
            (11, Unit::Years),
            (u32::MAX, Unit::Years),
            (u32::MAX, Unit::Months),
            (u32::MAX, Unit::Weeks),
            (u32::MAX, Unit::Minutes),
        ] {
            assert_eq!(until(now, amount, unit), None);
        }
    }
}
