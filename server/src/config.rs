use anyhow::{Context, bail, ensure};
use lettre::{AsyncSmtpTransport, Tokio1Executor, message::Mailbox};
use std::{env, fs, net::SocketAddr, str::FromStr, time::Duration};

pub struct Mail {
    pub transport: AsyncSmtpTransport<Tokio1Executor>,
    pub from: Mailbox,
}

pub struct Settings {
    pub addr: SocketAddr,
    pub metrics: Option<SocketAddr>,
    pub proxies: usize,
    pub smtp: Option<Mail>,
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
impl Settings {
    pub fn load() -> anyhow::Result<Self> {
        let smtp = match (optional("SMTP_URL")?, optional("SMTP_FROM")?) {
            (None, None) => None,
            (Some(url), Some(from)) => {
                ensure!(url.starts_with("smtps://"), "SMTP_URL must use smtps://");
                let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(&url)
                    .map_err(|_| anyhow::anyhow!("Invalid SMTP_URL"))?
                    .timeout(Some(Duration::from_secs(10)))
                    .build();
                Some(Mail {
                    transport,
                    from: from.parse().context("Invalid SMTP_FROM")?,
                })
            }
            _ => bail!("Set SMTP_URL and SMTP_FROM together"),
        };
        let base: String = value("OPENROUTER_BASE_URL", "https://openrouter.ai/api/v1")?;
        let url = reqwest::Url::parse(&base).context("Invalid OPENROUTER_BASE_URL")?;
        let key = optional("OPENROUTER_API_KEY")?;
        ensure!(
            url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && (url.scheme() == "https"
                    || (url.scheme() == "http" && key.as_deref() == Some("fake"))),
            "OPENROUTER_BASE_URL requires HTTPS (HTTP allowed only with the development key fake)"
        );
        if let Some(key) = &key {
            ensure!(
                key.bytes().all(|b| b.is_ascii_graphic()),
                "Invalid OPENROUTER_API_KEY"
            );
        }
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
            smtp,
            key,
            endpoint: format!("{}/chat/completions", base.trim_end_matches('/')),
            model: value("OPENROUTER_MODEL", "openai/gpt-4.1-mini")?,
            timeout: Duration::from_secs(timeout),
            limit,
            pool_size,
        })
    }
}
