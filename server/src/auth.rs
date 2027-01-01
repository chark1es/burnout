use crate::{
    App, Body,
    db::{self, Tx},
    entitlements,
    error::{Error, Result},
    nutrition,
};
use axum::{
    Extension, Json,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use burnout_api::{ErrorCode::*, *};
use chrono::{DateTime, Utc};
use email_address::{EmailAddress, Options};
use rand::{Rng, RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::net::{IpAddr, SocketAddr};
use subtle::ConstantTimeEq;
use uuid::Uuid;

const COOKIE: &str = "__Host-burnout";
#[derive(Clone, Copy)]
pub struct Client {
    app: bool,
}
#[derive(Clone)]
pub struct Session {
    pub id: Uuid,
    digest: Vec<u8>,
    browser: bool,
}

fn digest(bytes: impl AsRef<[u8]>) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}
fn random<const N: usize>() -> String {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Compares digests in constant time. Without an expected token nothing matches.
pub fn bearer(headers: &HeaderMap, expected: Option<&str>) -> bool {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or_default();
    expected.is_some_and(|expected| digest(token).ct_eq(&digest(expected)).into())
}

fn bucket(scope: &str, subject: &str) -> Vec<u8> {
    digest(format!("{scope}:{subject}"))
}
pub async fn rate(pool: &PgPool, scope: &str, subject: &str, max: i32, seconds: i32) -> Result<()> {
    let (hits, wait): (i32, i32) = sqlx::query_as(
        "INSERT INTO rate_limits AS r(bucket,hits,expires_at)
        VALUES ($1,1,now()+make_interval(secs=>$2::integer))
        ON CONFLICT(bucket) DO UPDATE SET
            hits=CASE WHEN r.expires_at<=now() THEN 1 ELSE least(r.hits+1,1000000) END,
            expires_at=CASE WHEN r.expires_at<=now() THEN excluded.expires_at ELSE r.expires_at END
        RETURNING hits,ceil(extract(epoch FROM expires_at-now()))::integer",
    )
    .bind(bucket(scope, subject))
    .bind(seconds)
    .fetch_one(pool)
    .await?;
    if hits > max {
        return Err(Error(
            RateLimited,
            "Too many requests. Try again later.",
            Some(wait.max(1) as u32),
        ));
    }
    Ok(())
}

pub fn address(headers: &HeaderMap, peer: IpAddr, proxies: usize) -> Result<IpAddr> {
    let ip = if proxies == 0 {
        peer
    } else {
        headers
            .get_all("x-forwarded-for")
            .iter()
            .rev()
            .flat_map(|h| h.to_str().unwrap_or("").rsplit(','))
            .nth(proxies - 1)
            .and_then(|ip| ip.trim().parse::<IpAddr>().ok())
            .ok_or_else(Error::invalid)?
    };
    Ok(match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & (u128::MAX << 64)).into()),
        v4 => v4,
    })
}

pub async fn client(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Result<Response> {
    let ip = address(req.headers(), peer.ip(), app.cfg.proxies)?;
    if let Some(version) = req.headers().get("x-burnout-version") {
        let version = version
            .to_str()
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or_else(Error::invalid)?;
        if version < CLIENT_VERSION && !req.uri().path().ends_with("/config") {
            return Err(Error(ClientOutdated, "Update the app to continue.", None));
        }
    }
    let native = match req
        .headers()
        .get(CLIENT_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        Some(APP_CLIENT) => true,
        Some(WEB_CLIENT) => false,
        _ if req.uri().path().ends_with("/config") => false,
        None if req.headers().contains_key(header::AUTHORIZATION)
            && !req.uri().path().ends_with("/auth/code")
            && !req.uri().path().ends_with("/auth/verify") =>
        {
            true
        }
        _ => return Err(Error(Forbidden, "The client header is required.", None)),
    };
    rate(&app.db, "ip", &ip.to_string(), 1200, 60).await?;
    if req.uri().path().contains("/auth/")
        || req.uri().path().ends_with("/delete-code")
        || req.method() == axum::http::Method::DELETE
    {
        rate(&app.db, "auth-ip", &ip.to_string(), 100, 900).await?;
    }
    req.extensions_mut().insert(ip);
    req.extensions_mut().insert(Client { app: native });
    Ok(next.run(req).await)
}

fn cookie(token: &str) -> String {
    let max = if token.is_empty() { 0 } else { 2592000 };
    format!("{COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={max}")
}
fn set_cookie(res: &mut Response, token: &str) {
    res.headers_mut()
        .insert(header::SET_COOKIE, cookie(token).parse().unwrap());
}
pub async fn authenticate(
    State(app): State<App>,
    Extension(client): Extension<Client>,
    mut req: Request,
    next: Next,
) -> Result<Response> {
    let token = if client.app {
        req.headers()
            .get(header::AUTHORIZATION)
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
    } else {
        req.headers()
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|s| s.split(';'))
            .filter_map(|s| s.trim().split_once('='))
            .find(|(name, _)| *name == COOKIE)
            .map(|(_, v)| v)
    }
    .filter(|s| {
        s.len() == 43
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
    .ok_or_else(Error::signed_out)?
    .to_owned();
    let digest = digest(&token);
    let id: Option<Uuid> = sqlx::query_scalar("SELECT account_for_session($1)")
        .bind(&digest)
        .fetch_one(&app.db)
        .await?;
    let id = id.ok_or_else(Error::signed_out)?;
    rate(&app.db, "user", &id.to_string(), 600, 60).await?;
    // Bound in-flight large payloads before axum buffers or deserializes them.
    let _slot = if req.uri().path().ends_with("/sync") {
        Some(
            app.sync_slots
                .acquire()
                .await
                .map_err(|_| Error::internal())?,
        )
    } else if req.uri().path().ends_with("/estimate") {
        Some(
            app.estimate_slots
                .acquire()
                .await
                .map_err(|_| Error::internal())?,
        )
    } else {
        None
    };
    req.extensions_mut().insert(Session {
        id,
        digest,
        browser: !client.app,
    });
    let mut res = next.run(req).await;
    if !client.app
        && !res.headers().contains_key(header::SET_COOKIE)
        && res.status() != StatusCode::UNAUTHORIZED
    {
        set_cookie(&mut res, &token)
    }
    Ok(res)
}

pub fn normalize(email: &str) -> Option<String> {
    let email = email.trim().to_ascii_lowercase();
    let options = Options::default()
        .with_required_tld()
        .without_domain_literal()
        .without_display_text();
    (email.len() <= 254
        && email.bytes().all(|b| b.is_ascii_graphic())
        && !email.contains(['<', '>', ',', ';', '"'])
        && EmailAddress::parse_with_options(&email, options).is_ok())
    .then_some(email)
}

async fn user(tx: &mut Tx, id: Uuid) -> Result<User> {
    let (email, first, last, created): (String, String, String, DateTime<Utc>) = sqlx::query_as(
        "SELECT email,first_name,last_name,created_at FROM accounts WHERE user_id=$1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Error::signed_out)?;
    Ok(User {
        id: id.to_string(),
        email,
        name: Some(Name { first, last }),
        created_at: created.to_rfc3339(),
    })
}
async fn issue(mut tx: Tx, id: Uuid, client: Client) -> Result<Response> {
    let token = random::<32>();
    sqlx::query("INSERT INTO sessions(user_id,digest) VALUES($1,$2)")
        .bind(id)
        .bind(digest(&token))
        .execute(&mut *tx)
        .await?;
    let user = user(&mut tx, id).await?;
    tx.commit().await?;
    let mut res = Json(AuthResponse {
        user,
        token: client.app.then(|| token.clone()),
    })
    .into_response();
    if !client.app {
        set_cookie(&mut res, &token)
    }
    Ok(res)
}
pub async fn me(State(app): State<App>, Extension(s): Extension<Session>) -> Result<Json<Me>> {
    let mut tx = db::scoped(&app.db, s.id).await?;
    let response = Me {
        user: user(&mut tx, s.id).await?,
        entitlements: entitlements::active(&mut tx, s.id).await?,
        estimates: nutrition::usage(&mut tx, s.id, app.cfg.limit).await?,
    };
    tx.commit().await?;
    Ok(Json(response))
}
pub async fn name(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    Body(body): Body<Name>,
) -> Result<Json<User>> {
    let name = body.tidy().ok_or_else(Error::invalid)?;
    let mut tx = db::scoped(&app.db, s.id).await?;
    sqlx::query("UPDATE accounts SET first_name=$2,last_name=$3 WHERE user_id=$1")
        .bind(s.id)
        .bind(name.first)
        .bind(name.last)
        .execute(&mut *tx)
        .await?;
    let user = user(&mut tx, s.id).await?;
    tx.commit().await?;
    Ok(Json(user))
}
fn cleared(s: &Session) -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    if s.browser {
        set_cookie(&mut res, "")
    }
    res
}
async fn end(app: App, s: Session, all: bool) -> Result<Response> {
    let mut tx = db::scoped(&app.db, s.id).await?;
    db::lock(&mut tx, s.id).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND ($2 OR digest=$3)")
        .bind(s.id)
        .bind(all)
        .bind(&s.digest)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(cleared(&s))
}
pub async fn logout(State(app): State<App>, Extension(s): Extension<Session>) -> Result<Response> {
    end(app, s, false).await
}
pub async fn logout_all(
    State(app): State<App>,
    Extension(s): Extension<Session>,
) -> Result<Response> {
    end(app, s, true).await
}

fn code_hash(challenge: &str, code: &str) -> Vec<u8> {
    Sha256::new()
        .chain_update(b"burnout:email-code:v1\0")
        .chain_update(challenge)
        .chain_update(code)
        .finalize()
        .to_vec()
}

async fn send(
    app: &App,
    ip: IpAddr,
    email: String,
    delete_for: Option<Uuid>,
) -> Result<Json<CodeSent>> {
    let review = app.cfg.review.as_ref().filter(|(addr, _)| addr == &email);
    if review.is_none() && app.cfg.mail.is_none() {
        return Err(crate::mail::unavailable());
    }
    rate(&app.db, "send-ip", &ip.to_string(), 20, 3600).await?;
    rate(&app.db, "send", &email, 5, 900).await?;
    rate(&app.db, "send-hour", &email, 10, 3600).await?;
    let code = match review {
        Some((_, code)) => code.clone(),
        None => format!(
            "{:0CODE_DIGITS$}",
            OsRng.gen_range(0..10u32.pow(CODE_DIGITS as u32))
        ),
    };
    let challenge = random::<32>();
    sqlx::query(
        "INSERT INTO challenges(challenge_hash,code_hash,email,delete_for) VALUES($1,$2,$3,$4)",
    )
    .bind(digest(&challenge))
    .bind(code_hash(&challenge, &code))
    .bind(&email)
    .bind(delete_for)
    .execute(&app.db)
    .await?;
    if review.is_none() {
        crate::mail::send(app, &email, &code, delete_for.is_some()).await?;
    }
    Ok(Json(CodeSent {
        challenge,
        expires_in_s: 600,
        resend_in_s: 30,
    }))
}

pub async fn code(
    State(app): State<App>,
    Extension(ip): Extension<IpAddr>,
    Body(body): Body<CodeRequest>,
) -> Result<Json<CodeSent>> {
    let email = normalize(&body.email).ok_or_else(Error::invalid)?;
    send(&app, ip, email, None).await
}

pub async fn delete_code(
    State(app): State<App>,
    Extension(ip): Extension<IpAddr>,
    Extension(s): Extension<Session>,
) -> Result<Json<CodeSent>> {
    let mut tx = db::scoped(&app.db, s.id).await?;
    let email = user(&mut tx, s.id).await?.email;
    tx.commit().await?;
    send(&app, ip, email, Some(s.id)).await
}

async fn consume(
    app: &App,
    challenge: &str,
    code: &str,
    delete_for: Option<Uuid>,
) -> Result<(Tx, String)> {
    let invalid = || Error(InvalidCode, "This code is invalid or has expired.", None);
    let key = digest(challenge);
    // Commit the attempt before comparing, independently of the claim transaction.
    let mut attempt = app.db.begin().await?;
    let (email, expected): (String, Vec<u8>) = sqlx::query_as("SELECT * FROM try_code($1,$2)")
        .bind(&key)
        .bind(delete_for)
        .fetch_optional(&mut *attempt)
        .await?
        .ok_or_else(invalid)?;
    attempt.commit().await?;
    let code = code.replace([' ', '-'], "");
    if code.len() != CODE_DIGITS
        || !code.bytes().all(|b| b.is_ascii_digit())
        || !bool::from(expected.ct_eq(&code_hash(challenge, &code)))
    {
        return Err(invalid());
    }
    let mut tx = app.db.begin().await?;
    let claimed: bool = sqlx::query_scalar("SELECT consume_code($1,$2)")
        .bind(&key)
        .bind(&email)
        .fetch_one(&mut *tx)
        .await?;
    if !claimed {
        return Err(invalid());
    }
    Ok((tx, email))
}

pub async fn verify(
    State(app): State<App>,
    Extension(client): Extension<Client>,
    Body(body): Body<CodeSignIn>,
) -> Result<Response> {
    if body.device.len() > 200 {
        return Err(Error::invalid());
    }
    let (mut tx, email) = consume(&app, &body.challenge, &body.code, None).await?;
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT account_for_email($1)")
        .bind(&email)
        .fetch_one(&mut *tx)
        .await?;
    let id = existing.unwrap_or_else(Uuid::new_v4);
    db::scope(&mut tx, id).await?;
    if existing.is_none() {
        sqlx::query("INSERT INTO accounts(user_id,email) VALUES($1,$2)")
            .bind(id)
            .bind(email)
            .execute(&mut *tx)
            .await?;
    }
    issue(tx, id, client).await
}

pub async fn delete(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    Body(body): Body<DeleteAccount>,
) -> Result<Response> {
    let id = s.id.to_string();
    rate(&app.db, "delete", &id, 10, 900).await?;
    let (mut tx, email) = consume(&app, &body.challenge, &body.code, Some(s.id)).await?;
    db::scope(&mut tx, s.id).await?;
    sqlx::query("DELETE FROM accounts WHERE user_id=$1")
        .bind(s.id)
        .execute(&mut *tx)
        .await?;
    for (scope, key) in [
        ("delete", &id),
        ("user", &id),
        ("estimate", &id),
        ("send", &email),
        ("send-hour", &email),
    ] {
        sqlx::query("DELETE FROM rate_limits WHERE bucket=$1")
            .bind(bucket(scope, key))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(cleared(&s))
}
