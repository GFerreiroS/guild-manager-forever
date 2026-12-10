//! Raid Manager: un binario y un archivo `.db`.
//!
//! Uso: `raidmgr-server [--config config.toml]`. Los secretos llegan por el entorno
//! (`RAIDMGR_SECRET_KEY`, `RAIDMGR_BNET_CLIENT_SECRET`).

mod config;
mod jobs;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use raidmgr_db::{Actor, Db, instances};
use std::time::Duration;

use raidmgr_plugin_host::{Host, HostConfig};
use raidmgr_web::{AppState, WebConfig};
use tokio::sync::watch;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use crate::config::{Config, LogFormat, Secrets};

#[tokio::main]
async fn main() -> Result<()> {
    let path = config_path()?;
    let cfg = Config::load(&path)?;
    init_tracing(&cfg);
    let secrets = Secrets::from_env()?;
    run(cfg, secrets).await
}

fn config_path() -> Result<PathBuf> {
    let mut args = std::env::args().skip(1);
    let mut path = PathBuf::from("config.toml");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" | "-c" => path = args.next().context("falta la ruta tras --config")?.into(),
            "--version" | "-V" => {
                println!("raidmgr-server {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!(
                    "raidmgr-server [--config config.toml]\n\nSecretos por entorno: RAIDMGR_SECRET_KEY, RAIDMGR_BNET_CLIENT_SECRET"
                );
                std::process::exit(0);
            }
            other => bail!("argumento desconocido: {other}"),
        }
    }
    Ok(path)
}

fn init_tracing(cfg: &Config) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("{},sqlx=warn,tower_http=info", cfg.log.level)));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false);
    match cfg.log.format {
        LogFormat::Json => builder.json().init(),
        LogFormat::Pretty => builder.init(),
    }
}

async fn run(cfg: Config, secrets: Secrets) -> Result<()> {
    info!(version = env!("CARGO_PKG_VERSION"), db = %cfg.database.path.display(), "arrancando");
    let db = Db::open(&cfg.database.path, cfg.database.read_pool_size)
        .await
        .context("abrir la base de datos")?;

    // Primer arranque: instancias de Forever conocidas (el GM las ajusta desde la web).
    let actor = Actor::system();
    let mut tx = db.begin(&actor).await?;
    if instances::seed_forever(&mut tx).await? {
        info!("instancias de Forever cargadas");
    }
    // Marketplace oficial de plugins (D-100): el de config.toml.
    let official = cfg.marketplace.official.trim();
    raidmgr_db::marketplaces::ensure_official(&mut tx, (!official.is_empty()).then_some(official))
        .await?;
    tx.commit(&db).await?;

    if secrets.secret_key.is_none() {
        warn!("falta RAIDMGR_SECRET_KEY: no se podrán guardar secretos de plugins");
    }
    if cfg.security.developers.is_empty() {
        warn!(
            "security.developers está vacío: nadie podrá aprobar los registros. Pon tu nombre de usuario y regístrate"
        );
    }

    let host_cfg = HostConfig {
        public_url: cfg.server.public_url.trim_end_matches('/').to_owned(),
        dir: cfg.plugins.dir.clone(),
        cache_dir: Some(cfg.plugins.cache_dir.clone()),
        interactive_timeout: Duration::from_millis(cfg.plugins.interactive_timeout_ms),
        job_timeout: Duration::from_millis(cfg.plugins.job_timeout_ms),
        memory_limit_bytes: usize::try_from(cfg.plugins.memory_limit_mb << 20)
            .unwrap_or(usize::MAX),
        max_http_response_bytes: usize::try_from(cfg.plugins.max_http_response_mb << 20)
            .unwrap_or(usize::MAX),
        max_consecutive_failures: cfg.plugins.max_consecutive_failures,
        marketplace_dir: cfg.marketplace.dir.clone(),
        git_timeout: Duration::from_secs(cfg.marketplace.git_timeout_secs.max(5)),
        allow_local_marketplaces: false,
    };
    let host = Arc::new(
        Host::load(db.clone(), host_cfg, secrets.secret_key.clone())
            .await
            .context("cargar plugins")?,
    );
    info!(plugins = ?host.loaded(), "plugins cargados");
    let web_cfg = WebConfig {
        public_url: cfg.server.public_url.trim_end_matches('/').to_owned(),
        region: cfg.guild.region.clone(),
        guild_slug: cfg.guild.slug.clone(),
        developers: WebConfig::new_developers(&cfg.security.developers),
        session_ttl_days: cfg.security.session_ttl_days,
        allowed_sizes: cfg.rosters.allowed_sizes.clone(),
        materialize_weeks: cfg.events.materialize_weeks,
        fallback_locale: cfg.i18n.fallback_locale.clone(),
        secret_key: secrets.secret_key,
        backup_dir: (cfg.backup.keep > 0).then(|| cfg.backup.dir.clone()),
    };
    let state = AppState {
        db: db.clone(),
        cfg: Arc::new(web_cfg),
        host: host.clone(),
        limiter: Arc::default(),
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let job_cfg = jobs::JobConfig {
        backup_dir: cfg.backup.dir.clone(),
        backup_keep: cfg.backup.keep,
        materialize_weeks: cfg.events.materialize_weeks,
        starting_soon_minutes: cfg.events.starting_soon_minutes,
        max_consecutive_failures: cfg.plugins.max_consecutive_failures,
    };
    let handles = jobs::spawn_all(&db, &host, &job_cfg, &shutdown_rx);

    let listener = tokio::net::TcpListener::bind(&cfg.server.bind)
        .await
        .with_context(|| format!("escuchar en {}", cfg.server.bind))?;
    info!(bind = %cfg.server.bind, public_url = %cfg.server.public_url, "escuchando");
    let server =
        axum::serve(listener, raidmgr_web::router(state)).with_graceful_shutdown(async move {
            shutdown_signal().await;
            info!("apagando");
            let _ = shutdown_tx.send(true);
        });
    // Las conexiones SSE no terminan solas: tras la señal se dan 10 s para cerrar y se corta.
    let mut forced = shutdown_rx.clone();
    tokio::select! {
        r = server => r.context("servidor HTTP")?,
        () = async move {
            let _ = forced.changed().await;
            tokio::time::sleep(Duration::from_secs(10)).await;
        } => warn!("cierre forzado tras 10 s"),
    }

    for h in handles {
        let _ = h.await;
    }
    db.read.close().await;
    db.write_pool().close().await;
    info!("parado");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            warn!(error = %e, "no se pudo escuchar Ctrl+C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                warn!(error = %e, "no se pudo escuchar SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}
