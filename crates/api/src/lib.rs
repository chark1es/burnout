//! Wire types shared by the server and the app. See docs/REDESIGN.md.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Settings,
    Exercise,
    Workout,
    Animation,
    Food,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub kind: Kind,
    pub id: String,
    pub rev: i64,
    pub deleted: bool,
    pub data: Option<Value>,
}

/// `data: None` deletes the record. `base_rev` is 0 for one the server has not confirmed yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub kind: Kind,
    pub id: String,
    pub base_rev: i64,
    // Omitting a field must never turn a partial write into a deletion.
    #[serde(deserialize_with = "explicit_data")]
    pub data: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PushResult {
    Ok {
        kind: Kind,
        id: String,
        rev: i64,
    },
    Conflict {
        record: Record,
    },
    Rejected {
        kind: Kind,
        id: String,
        reason: String,
    },
}

fn explicit_data<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Value>, D::Error> {
    Option::deserialize(deserializer)
}

pub const CLIENT_VERSION: u32 = 2;
pub const CLIENT_HEADER: &str = "x-burnout-client";
pub const WEB_CLIENT: &str = "web";
pub const APP_CLIENT: &str = "app";
pub const MAX_CHANGES: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nutrition {
    pub kcal: u32,
    pub protein_mg: u32,
    pub carbs_mg: u32,
    pub fat_mg: u32,
    pub fiber_mg: Option<u32>,
    pub sugar_mg: Option<u32>,
    pub sat_fat_mg: Option<u32>,
    pub sodium_mg: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoodItem {
    pub name: String,
    pub amount: String,
    pub nutrition: Nutrition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    EntitlementRequired,
    QuotaReached,
    RateLimited,
    EstimateUnavailable,
    EstimateTimeout,
    InvalidImage,
    EmailTaken,
    BadCredentials,
    SignedOut,
    ClientOutdated,
    InvalidRequest,
    NotFound,
    MethodNotAllowed,
    WeakPassword,
    ResetUnavailable,
    InvalidCode,
    Forbidden,
    TooLarge,
    Internal,
    Timeout,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_s: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: ApiError,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub min_client: u32,
    pub password_reset: bool,
    pub estimates: bool,
}

/// All timestamp strings in this API are RFC 3339 UTC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub created_at: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthRequest {
    pub email: String,
    pub password: String,
    pub device: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthResponse {
    pub user: User,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangePassword {
    pub current: String,
    pub new: String,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteAccount {
    pub password: String,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetRequest {
    pub email: String,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetConfirm {
    pub email: String,
    pub code: String,
    #[serde(alias = "password")]
    pub new: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entitlement {
    pub feature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub used: u32,
    pub limit: u32,
    pub resets_at: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub user: User,
    pub entitlements: Vec<Entitlement>,
    pub estimates: Usage,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullQuery {
    #[serde(default)]
    pub since: i64,
    pub limit: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PullResponse {
    pub records: Vec<Record>,
    pub cursor: i64,
    pub more: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushRequest {
    pub changes: Vec<Change>,
}
/// The push cursor is informational. Only advance the client's read cursor from pull.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushResponse {
    pub results: Vec<PushResult>,
    pub cursor: i64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstimateRequest {
    pub text: String,
    pub detail: Option<String>,
    pub image: Option<String>,
    pub locale: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Low,
    Medium,
    High,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estimate {
    pub name: String,
    pub items: Vec<FoodItem>,
    pub total: Nutrition,
    pub confidence: Confidence,
    pub assumptions: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EstimateResponse {
    Ok { estimate: Estimate },
    Unclear { question: String },
}
