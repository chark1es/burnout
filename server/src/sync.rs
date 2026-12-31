use crate::{
    App, Body,
    auth::Session,
    db,
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    extract::{Query, State, rejection::QueryRejection},
};
use burnout_api::{
    Change, Kind, MAX_CHANGES, PullQuery, PullResponse, PushRequest, PushResponse, PushResult,
    Record,
};
use burnout_core::{MAX_ANIMATIONS, MAX_EXERCISES, MAX_FILE_BYTES, MAX_FOODS, MAX_WORKOUTS};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const RECORD_BYTES: usize = 512 * 1024;
const PAGE_BYTES: usize = 8 * 1024 * 1024;

// Leave room for the diary envelope, device settings and a workout in progress.
const ACCOUNT_BYTES: i64 = (MAX_FILE_BYTES - 2 * 1024 * 1024) as i64;

fn count_limit(kind: Kind) -> i64 {
    match kind {
        Kind::Settings => 1,
        Kind::Exercise => MAX_EXERCISES as i64,
        Kind::Workout => (MAX_WORKOUTS - 1) as i64,
        Kind::Animation => MAX_ANIMATIONS as i64,
        Kind::Food => MAX_FOODS as i64,
    }
}

fn validate(change: &Change) -> std::result::Result<Option<Value>, String> {
    let id = &change.id;
    if change.base_rev < 0
        || id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return Err("Invalid ID or revision.".into());
    }
    let Some(data) = &change.data else {
        if change.kind == Kind::Settings {
            return Err("Settings cannot be deleted.".into());
        }
        return Ok(None);
    };
    let canonical = burnout_core::sync::validate_record(change.kind, id, data)?;
    let bytes = serde_json::to_vec(&canonical).map_err(|_| "Invalid data.")?;
    if bytes.len() > RECORD_BYTES || bytes.windows(6).any(|w| w == br"\u0000") {
        return Err("Invalid or oversized record.".into());
    }
    Ok(Some(canonical))
}

pub async fn push(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    Body(input): Body<PushRequest>,
) -> Result<Json<PushResponse>> {
    if input.changes.len() > MAX_CHANGES {
        return Err(Error::invalid());
    }
    let mut keys = BTreeSet::new();
    let checked: Vec<_> = input
        .changes
        .into_iter()
        .map(|c| {
            let data = if keys.insert((c.kind, c.id.clone())) {
                validate(&c)
            } else {
                Err("Duplicate change.".into())
            };
            (c.kind, c.id, c.base_rev, data)
        })
        .collect();
    let mut tx = db::scoped(&app.db, s.id).await?;
    let initial = db::lock(&mut tx, s.id).await?;
    let usage: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT kind,count(*),sum(data_bytes) FROM records
         WHERE user_id=$1 AND data IS NOT NULL GROUP BY kind",
    )
    .bind(s.id)
    .fetch_all(&mut *tx)
    .await?;
    let mut counts = BTreeMap::new();
    let mut total = 0;
    for (kind, count, bytes) in usage {
        counts.insert(kind, count);
        total += bytes;
    }
    let mut cursor = initial;
    let mut results = Vec::with_capacity(checked.len());
    let mut conflict_bytes = 0;
    for (kind, id, base, data) in checked {
        let mut data = match data {
            Ok(value) => value,
            Err(reason) => {
                results.push(PushResult::Rejected { kind, id, reason });
                continue;
            }
        };
        let key = json!(kind);
        let name = key.as_str().unwrap();
        let old: Option<(i64, Option<Value>, i32)> = sqlx::query_as(
            "SELECT rev,data,coalesce(data_bytes,0) FROM records
             WHERE user_id=$1 AND kind=$2 AND id=$3",
        )
        .bind(s.id)
        .bind(name)
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?;
        let mut old_bytes = 0;
        if let Some((rev, previous, bytes)) = old {
            old_bytes = i64::from(bytes);
            if let (Kind::Settings, Some(data), Some(previous)) = (kind, &mut data, &previous) {
                burnout_core::sync::keep_details(data, previous);
            }
            // An identical replay (including deletion) is a successful no-op,
            // even when the previous response was lost.
            if data == previous {
                results.push(PushResult::Ok { kind, id, rev });
                continue;
            }
            if base != rev {
                conflict_bytes += serde_json::to_vec(&previous).unwrap().len();
                if conflict_bytes > PAGE_BYTES {
                    return Err(Error(
                        burnout_api::ErrorCode::TooLarge,
                        "Pull changes first or send a smaller batch.",
                        None,
                    ));
                }
                results.push(PushResult::Conflict {
                    record: Record {
                        kind,
                        id,
                        rev,
                        deleted: previous.is_none(),
                        data: previous,
                    },
                });
                continue;
            }
        }
        // Charge only growth. A full or oversized account can still shrink and delete.
        let count = counts.entry(name.to_owned()).or_default();
        let next_count = *count + i64::from(data.is_some()) - i64::from(old_bytes > 0);
        let room = if next_count > count_limit(kind) {
            0
        } else {
            (ACCOUNT_BYTES - total).max(0)
        };
        // Use the same uncompressed JSON size as the stored column. A restored
        // database may be missing a key the device has already seen at a higher base.
        let written: Option<i32> = sqlx::query_scalar(
            "INSERT INTO records(user_id,kind,id,rev,data)
                SELECT $1,$2,$3,$4,$5::jsonb WHERE coalesce(octet_length($5::jsonb::text),0) <= $6::bigint
            ON CONFLICT(user_id,kind,id) DO UPDATE SET rev=excluded.rev,data=excluded.data
            RETURNING coalesce(data_bytes,0)",
        )
        .bind(s.id)
        .bind(name)
        .bind(&id)
        .bind(cursor + 1)
        .bind(data)
        .bind(old_bytes + room)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(bytes) = written else {
            results.push(PushResult::Rejected {
                kind,
                id,
                reason: "The account is full. Delete some records and try again.".into(),
            });
            continue;
        };
        *count = next_count;
        total += i64::from(bytes) - old_bytes;
        cursor += 1;
        results.push(PushResult::Ok {
            kind,
            id,
            rev: cursor,
        });
    }
    if cursor != initial {
        sqlx::query("UPDATE accounts SET revision=$1 WHERE user_id=$2")
            .bind(cursor)
            .bind(s.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(PushResponse { results, cursor }))
}

pub async fn pull(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    query: std::result::Result<Query<PullQuery>, QueryRejection>,
) -> Result<Json<PullResponse>> {
    let Query(PullQuery { since, limit }) = query.map_err(|_| Error::invalid())?;
    let limit = limit.unwrap_or(100);
    if since < 0 || !(1..=MAX_CHANGES).contains(&limit) {
        return Err(Error::invalid());
    }
    let mut tx = app
        .db
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .await?;
    db::scope(&mut tx, s.id).await?;
    let (generation, revision): (Uuid, i64) = sqlx::query_as(
        "SELECT generation,revision FROM sync_generation CROSS JOIN accounts WHERE user_id=$1",
    )
    .bind(s.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Error::signed_out)?;
    // One snapshot, one lookahead row. A record overwritten between pages
    // always reappears above the last delivered revision.
    let mut stream = sqlx::query_as::<_, (String, String, i64, Option<Value>)>(
        "SELECT kind,id,rev,data FROM records WHERE user_id=$1 AND rev>$2 ORDER BY rev LIMIT $3",
    )
    .bind(s.id)
    .bind(since)
    .bind(limit as i64 + 1)
    .fetch(&mut *tx);
    // A restore can put the server behind a device.
    let mut cursor = since.min(revision);
    let mut bytes = 0;
    let mut records = Vec::new();
    let mut more = false;
    use futures_util::TryStreamExt;
    while let Some((kind, id, rev, data)) = stream.try_next().await? {
        bytes += serde_json::to_vec(&data).unwrap().len();
        if records.len() == limit || bytes > PAGE_BYTES {
            more = true;
            break;
        }
        let kind = serde_json::from_value(Value::String(kind)).map_err(|_| Error::internal())?;
        records.push(Record {
            kind,
            id,
            rev,
            deleted: data.is_none(),
            data,
        });
        cursor = rev;
    }
    drop(stream);
    tx.commit().await?;
    Ok(Json(PullResponse {
        generation: generation.to_string(),
        records,
        cursor,
        more,
    }))
}
