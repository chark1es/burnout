use crate::auth::normalize;
use anyhow::{Context, bail, ensure};
use burnout_api::CODE_DIGITS;
use email_address::{EmailAddress, Options};
use std::{env, fs, net::SocketAddr, str::FromStr, time::Duration};

pub struct Mail {
    pub endpoint: String,
    pub key: String,
    pub from: String,
}

pub struct Settings {
    pub addr: SocketAddr,
    pub metrics: Option<SocketAddr>,
    pub proxies: usize,
    pub mail: Option<Mail>,
    pub review: Option<(String, String)>,
    pub ota_token: Option<String>,
    pub admin_token: Option<String>,
    pub key: Option<String>,
    pub endpoint: String,
    pub model: String,
    pub timeout: Duration,
    pub limit: u32,
    pub pool_size: u32,
}

fn optional(name: &str) -> anyhow::Result<Option<String>> {
    let path = format!("{name}_FILE");
    let read = |key: &str| match env::var(key) {
        Ok(v) => Ok(Some(v)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => bail!("Invalid UTF-8 in {key}"),
    };
    let value = match (read(name)?, read(&path)?) {
        (Some(_), Some(_)) => bail!("Set only one of {name} and {path}"),
        (None, Some(p)) => Some(
            fs::read_to_string(p)
                .with_context(|| format!("Cannot read {path}"))?
                .trim_end()
                .to_owned(),
        ),
        (v, None) => v,
    };
    Ok(value.filter(|s| !s.is_empty()))
}
fn token(name: &str) -> anyhow::Result<Option<String>> {
    let token = optional(name)?;
    ensure!(
        token
            .as_ref()
            .is_none_or(|t| t.len() >= 32 && t.bytes().all(|b| b.is_ascii_graphic())),
        "Use at least 32 printable non-space ASCII characters for {name}"
    );
    Ok(token)
}
fn value<T: FromStr>(name: &str, default: &str) -> anyhow::Result<T> {
    optional(name)?
        .as_deref()
        .unwrap_or(default)
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid {name}"))
}
pub fn database() -> anyhow::Result<String> {
    optional("DATABASE_URL")?.context("DATABASE_URL or DATABASE_URL_FILE is required")
}
pub fn address() -> anyhow::Result<SocketAddr> {
    value("LISTEN_ADDR", "0.0.0.0:8080")
}
fn provider(name: &str, default: &str) -> anyhow::Result<(Option<String>, String)> {
    let key = optional(&format!("{name}_API_KEY"))?;
    let base: String = value(&format!("{name}_BASE_URL"), default)?;
    let url = reqwest::Url::parse(&base).with_context(|| format!("Invalid {name}_BASE_URL"))?;
    ensure!(
        url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && (url.scheme() == "https"
                || (url.scheme() == "http" && key.as_deref() == Some("fake"))),
        "{name}_BASE_URL requires HTTPS (HTTP allowed only with the development key fake)"
    );
    if let Some(key) = &key {
        ensure!(
            key.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid {name}_API_KEY"
        );
    }
    Ok((key, base.trim_end_matches('/').to_owned()))
}

fn review_code(code: &str) -> bool {
    let digits = code.as_bytes();
    digits.len() == CODE_DIGITS
        && digits.iter().all(u8::is_ascii_digit)
        && !digits
            .iter()
            .any(|d| digits.iter().filter(|other| *other == d).count() >= 6)
        && !digits.as_chunks::<2>().0.iter().all(|[a, b]| a == b)
        && !(1..=CODE_DIGITS / 2).any(|n| digits[n..] == digits[..CODE_DIGITS - n])
        && ![1, 9].iter().any(|step| {
            digits
                .windows(2)
                .all(|w| (w[0] - b'0' + step) % 10 == w[1] - b'0')
        })
}

impl Settings {
    pub fn load() -> anyhow::Result<Self> {
        let (resend, base) = provider("RESEND", "https://api.resend.com")?;
        let mail = match (resend, optional("EMAIL_FROM")?) {
            (None, None) => None,
            (Some(key), Some(from)) => {
                let sender = EmailAddress::parse_with_options(
                    &from,
                    Options::default()
                        .with_required_tld()
                        .without_domain_literal(),
                )
                .map_err(|_| anyhow::anyhow!("Invalid EMAIL_FROM"))?;
                ensure!(
                    !from.chars().any(char::is_control)
                        && !from.contains([',', ';'])
                        && normalize(sender.email()).is_some(),
                    "Invalid EMAIL_FROM"
                );
                Some(Mail {
                    key,
                    from,
                    endpoint: format!("{base}/emails"),
                })
            }
            _ => bail!("Set RESEND_API_KEY and EMAIL_FROM together"),
        };
        let review = match (optional("REVIEW_EMAIL")?, optional("REVIEW_CODE")?) {
            (None, None) => None,
            (Some(email), Some(code)) => {
                ensure!(
                    review_code(&code),
                    "Use {CODE_DIGITS} random digits for REVIEW_CODE"
                );
                Some((normalize(&email).context("Invalid REVIEW_EMAIL")?, code))
            }
            _ => bail!("Set REVIEW_EMAIL and REVIEW_CODE together"),
        };
        let ota_token = token("OTA_UPLOAD_TOKEN")?;
        let admin_token = token("ADMIN_API_TOKEN")?;
        ensure!(
            admin_token.is_none() || admin_token != ota_token,
            "Use different values for ADMIN_API_TOKEN and OTA_UPLOAD_TOKEN"
        );
        let (key, base) = provider("OPENROUTER", "https://openrouter.ai/api/v1")?;
        let timeout: u64 = value("OPENROUTER_TIMEOUT_S", "20")?;
        let limit = value("ESTIMATES_DAILY_LIMIT", "20")?;
        let pool_size = value("DB_POOL_SIZE", "12")?;
        let proxies = value("TRUSTED_PROXIES", "0")?;
        ensure!(
            (1..=60).contains(&timeout),
            "OPENROUTER_TIMEOUT_S must be 1..60"
        );
        ensure!(
            (1..=10000).contains(&limit),
            "ESTIMATES_DAILY_LIMIT must be 1..10000"
        );
        ensure!(
            (1..=100).contains(&pool_size),
            "DB_POOL_SIZE must be 1..100"
        );
        ensure!(proxies <= 16, "TRUSTED_PROXIES must be 0..16");
        Ok(Self {
            addr: address()?,
            metrics: optional("METRICS_ADDR")?
                .map(|a| a.parse())
                .transpose()
                .context("Invalid METRICS_ADDR")?,
            proxies,
            mail,
            review,
            ota_token,
            admin_token,
            key,
            endpoint: format!("{base}/chat/completions"),
            model: value("OPENROUTER_MODEL", "openai/gpt-6-luna")?,
            timeout: Duration::from_secs(timeout),
            limit,
            pool_size,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reviewer_uses_random_digits() {
        for weak in [
            "11111112", "11223344", "1234567", "12345678", "98765432", "89012345", "11111111",
            "12121212", "02130213", "1234 567", "1234567a",
        ] {
            assert!(!super::review_code(weak));
        }
        assert!(super::review_code("03826914"));
    }
}
