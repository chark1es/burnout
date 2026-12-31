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

pub const CLIENT_VERSION: u32 = 3;
/// Length of an emailed one-time code.
pub const CODE_DIGITS: usize = 8;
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
    SignedOut,
    ClientOutdated,
    InvalidRequest,
    NotFound,
    MethodNotAllowed,
    /// The service cannot send sign-in codes right now, or is not set up to.
    EmailUnavailable,
    /// Wrong, used, expired or tried too often. One answer for all of them.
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
    /// Whether codes can be emailed, and so whether anyone can sign in.
    pub sign_in: bool,
    pub estimates: bool,
}

/// All timestamp strings in this API are RFC 3339 UTC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    /// Always sent, with empty fields until someone gives a name. Missing only
    /// from a service that predates names, so clients must not ask for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Name>,
    pub created_at: String,
}

/// Longest first or last name, in characters.
pub const MAX_NAME: usize = 50;

/// What to call someone. The last name can be empty: not everybody has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Name {
    pub first: String,
    pub last: String,
}
impl Name {
    /// Trim and collapse spaces. None if the first name is missing, or either
    /// is too long or holds control characters.
    pub fn tidy(&self) -> Option<Self> {
        let clean = |text: &str| {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            (text.chars().count() <= MAX_NAME && !text.contains(char::is_control)).then_some(text)
        };
        let name = Self {
            first: clean(&self.first)?,
            last: clean(&self.last)?,
        };
        (!name.first.is_empty()).then_some(name)
    }
    pub fn full(&self) -> String {
        format!("{} {}", self.first, self.last).trim().to_owned()
    }
}

/// Ask for a one-time code. The answer is the same whether or not the address has an account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRequest {
    pub email: String,
}
/// `challenge` is random and stays on the device that asked, so a code that
/// is overheard or read out to someone else does not work anywhere else.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSent {
    pub challenge: String,
    pub expires_in_s: u32,
    pub resend_in_s: u32,
}
/// Sign in. The first use of an address creates its account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSignIn {
    pub challenge: String,
    pub code: String,
    pub device: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthResponse {
    pub user: User,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// Needs a code requested through the signed-in account for this purpose.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteAccount {
    pub challenge: String,
    pub code: String,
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
    /// Changes when the service returns to an older copy of its database.
    /// Revisions from another generation mean nothing.
    pub generation: String,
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

/// Roughly where a meal was eaten, in hundredths of a degree. The unit itself
/// rules out anything finer than about a kilometre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub lat: i16,
    pub lon: i16,
}
impl Area {
    pub fn valid(self) -> bool {
        (-9_000..=9_000).contains(&self.lat) && (-18_000..=18_000).contains(&self.lon)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstimateRequest {
    pub text: String,
    pub detail: Option<String>,
    pub image: Option<String>,
    pub locale: String,
    /// Older clients only asked for permission to send meals to the model.
    #[serde(default)]
    pub web_search: bool,
    /// Only with permission, and only for a meal logged on the day itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<Area>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn name(first: &str, last: &str) -> Name {
        Name {
            first: first.into(),
            last: last.into(),
        }
    }

    #[test]
    fn names_are_tidied_but_not_judged() {
        assert_eq!(
            name("  Mary  Ann ", " O’Neil-Núñez ").tidy(),
            Some(name("Mary Ann", "O’Neil-Núñez"))
        );
        let mononym = name("Sukarno", " ").tidy().unwrap();
        assert_eq!(
            (mononym.last.as_str(), mononym.full().as_str()),
            ("", "Sukarno")
        );
        assert!(name(&"é".repeat(MAX_NAME), "").tidy().is_some());
        for bad in [
            name(" ", "Rivera"),
            name(&"é".repeat(MAX_NAME + 1), ""),
            name("Sam", &"a".repeat(MAX_NAME + 1)),
            name("Sam\u{0}", ""),
        ] {
            assert_eq!(bad.tidy(), None);
        }
    }

    #[test]
    fn a_service_without_names_is_not_an_unnamed_account() {
        let old: User =
            serde_json::from_str(r#"{"id":"1","email":"a@example.org","created_at":"now"}"#)
                .unwrap();
        assert_eq!(old.name, None);
    }
}
