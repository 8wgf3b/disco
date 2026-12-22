pub mod config;
use std::fs::create_dir_all;
use std::time::Duration;

use anyhow::{Context, Result};
use disco_core::{AppError, Outbound, OutboxHandle};
use disco_discord::run_delivery;
use disco_http::{Gateway, GatewayConfig, serve};
use dotenvy::dotenv;

use serenity::Client;
use serenity::all::GatewayIntents;
use tokio::task::JoinSet;
use tokio::time::sleep;
use tracing::{error, info};
use tracing_appender::{non_blocking::WorkerGuard, rolling::daily};

use crate::config::Config;
use disco_discord::Handler;
use disco_store::SqliteJobrepo;
use disco_store::get_pools;
use std::sync::Arc;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};
use tracing_subscriber::{Layer, Registry};

fn init_logging(log_dir: &str) -> Result<WorkerGuard> {
    create_dir_all(log_dir)?;
    let console_layer = console_subscriber::spawn::<Registry>();
    let (file_writer, guard) = tracing_appender::non_blocking(daily(log_dir, "disco.jsonl"));
    let stdout_filter = EnvFilter::new("info");
    let file_filter =
        EnvFilter::new("warn,disco_core=debug,disco_discord=debug,disco_store=debug,disco=debug");
    tracing_subscriber::registry()
        .with(console_layer)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(false)
                .with_filter(stdout_filter),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_writer(file_writer)
                .with_filter(file_filter),
        )
        .try_init()
        .context("installing tracing subscriber")?;
    Ok(guard)
}

async fn tick_producer(outbox: OutboxHandle, channel: u64) {
    info!("Initiated tick producer task @ {channel}");
    loop {
        let msg = Outbound::text(channel, "tock!");
        if let Err(AppError::OutboxClosed) = outbox.send(msg).await {
            info!("Outbox is closed. Closing the tick producer");
            break;
        }
        sleep(Duration::from_mins(15)).await;
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenv().context("No local .env file");
    let config = Config::from_env()?;
    let _log_guard = init_logging(&config.log_dir)?;
    info!("Config loaded");
    let pool = get_pools(&config.database_url)
        .await
        .context("Couldn't create sqlite connection pools")?;
    let job_repo = Arc::new(SqliteJobrepo::new(pool));
    let intents = GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::MESSAGE_CONTENT;
    //println!("{}", config.discord_token);
    let mut client = Client::builder(&config.discord_token, intents)
        .event_handler(Handler::new(config.guild_id, job_repo))
        .await
        .context("Err creating client")
        .inspect_err(|e| error!("{e:#}"))?;

    // Start listening for events by starting a single shard
    let (outbox, rx) = OutboxHandle::new(100);
    let mut jset = JoinSet::new();
    jset.spawn(run_delivery(rx, client.http.clone()));

    // HTTP send gateway (M3g) — an optional, loopback-only producer on the
    // outbox. Enabled by GATEWAY_CONFIG. `main` binds the listener itself so a
    // busy port fails loudly at startup, not inside a task.
    if let Some(gateway_cfg_path) = &config.gateway_config_path {
        let raw = std::fs::read_to_string(gateway_cfg_path)
            .with_context(|| format!("reading gateway config {gateway_cfg_path}"))?;
        let gw_cfg = toml::from_str::<GatewayConfig>(&raw)
            .with_context(|| format!("parsing gateway config {gateway_cfg_path}"))?;
        let bind = gw_cfg.server.bind.clone();
        let gateway = Gateway::new(gw_cfg, outbox.clone())
            .map_err(|e| anyhow::anyhow!("invalid gateway config: {e}"))?;
        let listener = tokio::net::TcpListener::bind(&bind)
            .await
            .with_context(|| format!("binding gateway listener on {bind}"))?;
        let bound_addr = listener.local_addr().unwrap();
        info!("HTTP send gateway listening on {bound_addr}");
        jset.spawn(async move {
            if let Err(e) = serve(listener, gateway).await {
                error!("HTTP gateway stopped: {e}");
            }
        });
    } else {
        info!("GATEWAY_CONFIG not set; HTTP send gateway disabled");
    }

    jset.spawn(tick_producer(outbox, config.tick_cid));
    client
        .start()
        .await
        .inspect_err(|e| error!("Discord client stopped with an error {e:#}"))?;
    info!("Closing program.");
    Ok(())
}
