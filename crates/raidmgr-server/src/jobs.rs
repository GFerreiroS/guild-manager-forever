//! Tareas en segundo plano (docs/04-arquitectura.md): todas son tareas de Tokio en el mismo
//! proceso. Cada una registra sus errores y sigue; ninguna tumba el servidor.

use std::sync::Arc;
use std::time::Duration;

use raidmgr_db::{
    Actor, Db, events, guild, notifications, now_ms, outbox, plugins, rosters, sessions,
};
use raidmgr_plugin_host::{CallError, Host};
use serde_json::json;
use tokio::sync::watch;
use tracing::{Instrument, info, info_span, warn};

const MINUTE: Duration = Duration::from_mins(1);
/// Cada cuánto se miran las tareas de plugins pendientes. Menor que la tarea más frecuente
/// (`1m`): si fuera igual, un pequeño retraso la dejaría para la vuelta siguiente (cada 2 min).
const PLUGIN_TICK: Duration = Duration::from_secs(15);
const DAY: Duration = Duration::from_hours(24);
const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone)]
pub struct JobConfig {
    pub backup_dir: std::path::PathBuf,
    pub backup_keep: usize,
    pub materialize_weeks: u32,
    pub starting_soon_minutes: i64,
    pub max_consecutive_failures: i64,
}

/// Lanza todas las tareas. Paran cuando `shutdown` cambia.
pub fn spawn_all(
    db: &Db,
    host: &Arc<Host>,
    cfg: &JobConfig,
    shutdown: &watch::Receiver<bool>,
) -> Vec<tokio::task::JoinHandle<()>> {
    let mut handles = Vec::new();
    {
        let (db, cfg) = (db.clone(), cfg.clone());
        handles.push(periodic("materialize", DAY, shutdown.clone(), move || {
            let (db, cfg) = (db.clone(), cfg.clone());
            async move { materialize(&db, &cfg).await }
        }));
    }
    {
        let (db, cfg) = (db.clone(), cfg.clone());
        handles.push(periodic("tick", MINUTE, shutdown.clone(), move || {
            let (db, cfg) = (db.clone(), cfg.clone());
            async move { tick(&db, &cfg).await }
        }));
    }
    {
        let db = db.clone();
        handles.push(periodic(
            "rosters-without-leader",
            DAY,
            shutdown.clone(),
            move || {
                let db = db.clone();
                async move { remind_without_leader(&db).await }
            },
        ));
    }
    {
        // Cada hora mira si ya está la copia de hoy (así no depende de a qué hora arrancó).
        let (db, cfg) = (db.clone(), cfg.clone());
        handles.push(periodic(
            "backup",
            Duration::from_hours(1),
            shutdown.clone(),
            move || {
                let (db, cfg) = (db.clone(), cfg.clone());
                async move { backup(&db, &cfg).await }
            },
        ));
    }
    {
        let db = db.clone();
        handles.push(periodic("cleanup", DAY, shutdown.clone(), move || {
            let db = db.clone();
            async move { cleanup(&db).await }
        }));
    }
    {
        let (db, host, max) = (db.clone(), host.clone(), cfg.max_consecutive_failures);
        handles.push(periodic(
            "plugin-schedules",
            PLUGIN_TICK,
            shutdown.clone(),
            move || {
                let (db, host) = (db.clone(), host.clone());
                async move { plugin_schedules(&db, &host, max).await }
            },
        ));
    }
    handles.push(tokio::spawn(
        outbox_loop(db.clone(), host.clone(), cfg.clone(), shutdown.clone())
            .instrument(info_span!("job", name = "outbox")),
    ));
    handles
}

/// Ejecuta `f` al arrancar y luego cada `every`, hasta el apagado.
fn periodic<F, Fut>(
    name: &'static str,
    every: Duration,
    mut shutdown: watch::Receiver<bool>,
    f: F,
) -> tokio::task::JoinHandle<()>
where
    F: Fn() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<()>> + Send,
{
    tokio::spawn(
        async move {
            let mut interval = tokio::time::interval(every);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        if let Err(e) = f().await {
                            warn!(error = %e, "tarea fallida");
                        }
                    }
                    _ = shutdown.changed() => break,
                }
            }
        }
        .instrument(info_span!("job", name)),
    )
}

async fn backup(db: &Db, cfg: &JobConfig) -> anyhow::Result<()> {
    if let Some(path) =
        raidmgr_db::backup::daily(db, &cfg.backup_dir, cfg.backup_keep, now_ms()).await?
    {
        info!(path = %path.display(), "copia de seguridad hecha");
    }
    Ok(())
}

async fn materialize(db: &Db, cfg: &JobConfig) -> anyhow::Result<()> {
    let Some(g) = guild::settings(&db.read).await? else {
        return Ok(());
    };
    let actor = Actor::system();
    let mut tx = db.begin(&actor).await?;
    let n = events::materialize_all(&mut tx, &g.timezone, cfg.materialize_weeks).await?;
    tx.commit(db).await?;
    if n > 0 {
        info!(created = n, "eventos generados");
    }
    Ok(())
}

async fn tick(db: &Db, cfg: &JobConfig) -> anyhow::Result<()> {
    let actor = Actor::system();
    let mut tx = db.begin(&actor).await?;
    events::tick(&mut tx, cfg.starting_soon_minutes).await?;
    tx.commit(db).await?;
    Ok(())
}

async fn remind_without_leader(db: &Db) -> anyhow::Result<()> {
    let list = rosters::without_leader(&db.read).await?;
    if list.is_empty() {
        return Ok(());
    }
    let actor = Actor::system();
    let mut tx = db.begin(&actor).await?;
    for (id, name) in list {
        notifications::notify_gms(
            &mut tx,
            "notif-roster-leader-vacant",
            &json!({ "roster": name }),
            Some(&format!("/rosters/{id}")),
        )
        .await?;
    }
    tx.commit(db).await?;
    Ok(())
}

async fn cleanup(db: &Db) -> anyhow::Result<()> {
    let now = now_ms();
    let sessions = sessions::purge_expired(db.write_pool(), now).await?;
    let delivered = outbox::purge_delivered(db.write_pool(), now, 7 * DAY_MS).await?;
    let logs = plugins::prune_logs(db.write_pool(), now - 30 * DAY_MS).await?;
    let external_logins = raidmgr_db::external_login::cleanup(db.write_pool(), now).await?;
    let password_links =
        raidmgr_db::password_reset::prune(db.write_pool(), now - 30 * DAY_MS).await?;
    info!(
        sessions,
        delivered, logs, external_logins, password_links, "limpieza hecha"
    );
    Ok(())
}

async fn plugin_schedules(db: &Db, host: &Host, max_failures: i64) -> anyhow::Result<()> {
    let now = now_ms();
    for (plugin_id, job) in plugins::due_jobs(&db.read, now).await? {
        let (status, error) = match host.run_job(&plugin_id, &job).await {
            Ok(()) => ("ok", None),
            // Ocupado con otra tarea: sigue pendiente y se intenta en la siguiente vuelta.
            Err(CallError::Unavailable | CallError::Busy) => continue,
            Err(CallError::Failed(e)) => {
                warn!(plugin = %plugin_id, job = %job, error = %e, "tarea de plugin fallida");
                // En su log también, para que el GM lo vea en la página del plugin.
                plugins::log(
                    db.write_pool(),
                    &plugin_id,
                    "error",
                    &format!("{job}: {e}"),
                    now,
                )
                .await?;
                let actor = Actor::system();
                let mut tx = db.begin(&actor).await?;
                plugins::record_failure(&mut tx, &plugin_id, max_failures, &e).await?;
                tx.commit(db).await?;
                ("error", Some(e))
            }
        };
        let every = host.job_every(&plugin_id, &job).unwrap_or(3_600_000);
        plugins::job_ran(
            db.write_pool(),
            &plugin_id,
            &job,
            status,
            error.as_deref(),
            now,
            now + every,
        )
        .await?;
    }
    Ok(())
}

/// Reparte el outbox: despierta tras cada commit y, por si acaso, cada 30 s (reintentos).
async fn outbox_loop(db: Db, host: Arc<Host>, cfg: JobConfig, mut shutdown: watch::Receiver<bool>) {
    let wake = db.outbox_wake();
    loop {
        if let Err(e) = outbox_round(&db, &host, &cfg).await {
            warn!(error = %e, "reparto del outbox fallido");
        }
        tokio::select! {
            () = wake.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(30)) => {}
            _ = shutdown.changed() => break,
        }
    }
}

async fn outbox_round(db: &Db, host: &Host, cfg: &JobConfig) -> anyhow::Result<()> {
    let now = now_ms();
    for e in outbox::undispatched(&db.read, 500).await? {
        let subs = host.subscribers(&e.kind, e.origin_plugin_id.as_deref());
        outbox::dispatch(db.write_pool(), e.id, &subs, now).await?;
    }
    for d in outbox::due_deliveries(&db.read, now, 100).await? {
        match host.deliver(&d.plugin_id, &d.event).await {
            Ok(()) => {
                outbox::mark_delivery(db.write_pool(), d.event.id, &d.plugin_id, true, None, now)
                    .await?;
                plugins::record_success(db.write_pool(), &d.plugin_id).await?;
            }
            // Desactivado, sin cargar u ocupado: se reintenta más tarde sin contar como fallo.
            Err(CallError::Unavailable | CallError::Busy) => {
                outbox::mark_delivery(
                    db.write_pool(),
                    d.event.id,
                    &d.plugin_id,
                    false,
                    Some("no disponible"),
                    now,
                )
                .await?;
            }
            Err(CallError::Failed(msg)) => {
                outbox::mark_delivery(
                    db.write_pool(),
                    d.event.id,
                    &d.plugin_id,
                    false,
                    Some(&msg),
                    now,
                )
                .await?;
                let actor = Actor::system();
                let mut tx = db.begin(&actor).await?;
                plugins::record_failure(&mut tx, &d.plugin_id, cfg.max_consecutive_failures, &msg)
                    .await?;
                tx.commit(db).await?;
            }
        }
    }
    Ok(())
}
