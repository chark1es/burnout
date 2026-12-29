use anyhow::{Context, ensure};
use burnout_server::{
    App, config, db,
    entitlements::{self, Event},
    fake,
};
use chrono::{Days, Utc};
use clap::{Parser, Subcommand, ValueEnum};
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use tokio::{net::TcpListener, signal};
use uuid::Uuid;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Serve,
    Migrate,
    /// Rotate the sync generation and invalidate credentials after restoring a backup.
    AfterRestore,
    Grant {
        email: String,
        feature: Feature,
        #[arg(long)]
        days: Option<u64>,
    },
    Revoke {
        email: String,
        feature: Feature,
    },
    Healthcheck,
    Fake,
}
#[derive(Clone, ValueEnum)]
enum Feature {
    Estimates,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use tracing_subscriber::{filter::Targets, prelude::*};
    tracing_subscriber::registry()
        .with(Targets::new().with_target("burnout_server", tracing::Level::INFO))
        .with(tracing_subscriber::fmt::layer().json().with_target(false))
        .init();
    match Cli::parse().command {
        Command::Serve => serve().await?,
        Command::Fake => {
            axum::serve(TcpListener::bind(config::address()?).await?, fake::router())
                .with_graceful_shutdown(shutdown())
                .await?;
        }
        Command::Migrate => {
            let pool = db::connect(&config::database()?, 1).await?;
            db::MIGRATIONS
                .run(&pool)
                .await
                .context("Migration failed")?;
        }
        Command::AfterRestore => {
            let pool = db::connect(&config::database()?, 1).await?;
            let mut tx = pool.begin().await?;
            let rotated = sqlx::query("UPDATE sync_generation SET generation=gen_random_uuid()")
                .execute(&mut *tx)
                .await?;
            ensure!(rotated.rows_affected() == 1, "Missing sync generation");
            sqlx::query("TRUNCATE sessions, challenges")
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM estimates WHERE pending_until IS NOT NULL")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        }
        Command::Grant { email, days, .. } => {
            let event = if let Some(n) = days {
                ensure!(n > 0, "Days must be positive");
                Event::Extend(
                    Utc::now()
                        .checked_add_days(Days::new(n))
                        .context("Invalid number of days")?,
                )
            } else {
                Event::Grant(None)
            };
            billing(&email, event).await?;
        }
        Command::Revoke { email, .. } => billing(&email, Event::Revoke).await?,
        Command::Healthcheck => {
            let mut addr = config::address()?;
            if addr.ip().is_unspecified() {
                addr.set_ip(if addr.is_ipv4() {
                    IpAddr::from([127, 0, 0, 1])
                } else {
                    IpAddr::from(std::net::Ipv6Addr::LOCALHOST)
                })
            }
            reqwest::Client::builder()
                .timeout(Duration::from_secs(3))
                .no_proxy()
                .build()?
                .get(format!("http://{addr}/readyz"))
                .send()
                .await?
                .error_for_status()?;
        }
    }
    Ok(())
}
async fn billing(email: &str, event: Event) -> anyhow::Result<()> {
    let pool = db::connect(&config::database()?, 1).await?;
    let id = db::lookup(&pool, &email.trim().to_lowercase())
        .await
        .ok()
        .flatten()
        .context("Cannot find account")?;
    entitlements::apply(&pool, id, "admin", &Uuid::new_v4().to_string(), event)
        .await
        .map_err(|_| {
            anyhow::anyhow!("Cannot update entitlements. Check administrative permissions.")
        })
}
async fn serve() -> anyhow::Result<()> {
    let cfg = config::Settings::load()?;
    let pool = db::connect(&config::database()?, cfg.pool_size).await?;
    let listener = TcpListener::bind(cfg.addr).await?;
    let metrics = cfg.metrics;
    let app = App::new(pool.clone(), cfg).await?;
    if let Some(addr) = metrics {
        let listener = TcpListener::bind(addr).await?;
        let router = app.metrics();
        tokio::spawn(async move {
            if axum::serve(listener, router).await.is_err() {
                tracing::error!("metrics listener failed")
            }
        });
    }
    let cleaner = pool.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(900));
        loop {
            interval.tick().await;
            if sqlx::query("SELECT clean_expired()")
                .execute(&cleaner)
                .await
                .is_err()
            {
                tracing::warn!("maintenance failed")
            }
        }
    });
    tracing::info!("listening");
    axum::serve(
        listener,
        app.router()
            .into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await?;
    pool.close().await;
    Ok(())
}
async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term =
            signal::unix::signal(signal::unix::SignalKind::terminate()).expect("signal handler");
        tokio::select! {_=signal::ctrl_c()=>{},_=term.recv()=>{}}
    }
    #[cfg(not(unix))]
    let _ = signal::ctrl_c().await;
    tracing::info!("draining");
}
