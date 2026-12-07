//! Tests de contrato: el plugin de ejemplo `hola`, compilado a `wasm32-wasip2`, contra el host real.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use raidmgr_db::{Area, Change};
use raidmgr_domain::GrantMode;
use raidmgr_plugin_host::{CallError, Component, HostConfig, Slot};
use raidmgr_plugin_testkit::TestHost;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Compila `plugin-hola` una vez (en su propia carpeta `target`, para no bloquear la del test).
fn hola_wasm() -> PathBuf {
    static WASM: OnceLock<PathBuf> = OnceLock::new();
    WASM.get_or_init(|| {
        let target_dir = root().join("target/contract");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(root())
            .args([
                "build",
                "--release",
                "--target",
                "wasm32-wasip2",
                "-p",
                "plugin-hola",
                "--target-dir",
            ])
            .arg(&target_dir)
            .status()
            .expect("lanzar cargo");
        assert!(
            status.success(),
            "no compila plugin-hola para wasm32-wasip2"
        );
        target_dir.join("wasm32-wasip2/release/plugin_hola.wasm")
    })
    .clone()
}

async fn hola() -> TestHost {
    TestHost::new(
        root().join("plugins-examples/hola/plugin.toml"),
        hola_wasm(),
    )
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn renders_panel_with_domain_read() {
    let t = hola().await;
    let c = t.character("Ana", "Perez").await.unwrap();
    let panel = t.render(Slot::CharacterPage, c, "es").await.expect("panel");
    assert_eq!(panel.title, "Hola");
    assert!(
        matches!(&panel.components[0], Component::Text(s) if s == "¡Hola, Ana Perez!"),
        "{:?}",
        panel.components
    );
    // Otro hueco: el plugin no pinta nada.
    assert!(t.render(Slot::EventPage, 1, "es").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn read_requires_grant() {
    let t = hola().await;
    let c = t.character("Ana", "Perez").await.unwrap();
    t.grant("read:characters", GrantMode::Deny).await.unwrap();
    // El plugin falla con permission-denied: no hay panel.
    assert!(t.render(Slot::CharacterPage, c, "es").await.is_none());
    assert!(
        t.logs()
            .await
            .unwrap()
            .iter()
            .any(|l| l.contains("permission-denied")),
        "{:?}",
        t.logs().await
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn events_kv_and_data() {
    let t = hola().await;
    let mut rx = t.db.subscribe();
    t.event("lineup.published", &serde_json::json!({ "event_id": 7 }))
        .await
        .unwrap();
    // Escribir en su almacén avisa a la web (tiempo real)…
    let mut got = Vec::new();
    while let Ok(c) = rx.try_recv() {
        got.push(c);
    }
    assert!(got.contains(&Change::Area(Area::Plugins)), "{got:?}");
    t.event("lineup.published", &serde_json::json!({ "event_id": 7 }))
        .await
        .unwrap();
    let data = t.data("event", 7, "hola").await.unwrap().expect("dato");
    assert!(data.contains("seen"));
    let c = t.character("Bea", "Ruiz").await.unwrap();
    while rx.try_recv().is_ok() {}
    let panel = t.render(Slot::CharacterPage, c, "en").await.unwrap();
    // …pero pintar un panel nunca, aunque el plugin escribiera (evita bucles de repintado).
    assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|c| c == Change::Area(Area::Plugins)));
    assert!(
        matches!(&panel.components[1], Component::Pairs(kv) if kv[0].1 == "2"),
        "{:?}",
        panel.components
    );
    assert!(
        t.logs()
            .await
            .unwrap()
            .iter()
            .any(|l| l.contains("convocatoria publicada: 7"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn action_emits_namespaced_event_and_respects_write_mode() {
    let t = hola().await;
    t.action("wave", None, None).await.unwrap();
    assert_eq!(
        t.emitted().await.unwrap(),
        vec!["plugin.raidmgr/hola.waved".to_owned()]
    );
    // Con la escritura en "proponer", el aviso queda como propuesta.
    t.grant("write:notifications", GrantMode::Propose)
        .await
        .unwrap();
    let user = {
        let actor = raidmgr_db::Actor::system();
        let mut tx = t.db.begin(&actor).await.unwrap();
        let u = raidmgr_db::users::register(
            &mut tx,
            "user9",
            None,
            raidmgr_domain::AccountStatus::Active,
            "password",
        )
        .await
        .unwrap();
        tx.commit(&t.db).await.unwrap();
        u.id
    };
    t.action("wave", None, Some(user)).await.unwrap();
    let props = t.proposals().await.unwrap();
    assert_eq!(props.len(), 1);
    assert_eq!(props[0].action, "notify-user");
    // Acción desconocida: error del plugin.
    assert!(matches!(
        t.action("nope", None, None).await,
        Err(CallError::Failed(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_plugin_is_unavailable() {
    let t = hola().await;
    t.set_enabled(false).await.unwrap();
    assert_eq!(
        t.action("wave", None, None).await,
        Err(CallError::Unavailable)
    );
    assert_eq!(
        t.host.subscribers("lineup.published", None),
        [] as [std::string::String; 0]
    );
    t.set_enabled(true).await.unwrap();
    assert_eq!(
        t.host.subscribers("lineup.published", None),
        vec!["raidmgr/hola".to_owned()]
    );
    // Un plugin no recibe sus propios eventos.
    assert_eq!(
        t.host.subscribers("lineup.published", Some("raidmgr/hola")),
        [] as [std::string::String; 0]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn schedules_and_webhooks() {
    let t = hola().await;
    t.job("tick").await.unwrap();
    assert_eq!(t.host.job_every("raidmgr/hola", "tick"), Some(3_600_000));
    // La cabecera con la URL del hook la pone el host; la que llegue de fuera se descarta.
    let r = t
        .host
        .hook(
            "raidmgr/hola",
            "POST",
            "/x",
            vec![("X-Raidmgr-Hook-Base".into(), "https://evil.example".into())],
            b"{}".to_vec(),
        )
        .await
        .unwrap();
    assert_eq!((r.status, r.body.as_slice()), (200, b"hola".as_slice()));
    assert!(
        r.headers.contains(&(
            "x-hola-base".into(),
            "http://localhost:8080/plugins/raidmgr/hola/hook".into()
        )),
        "{:?}",
        r.headers
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn identity_login_needs_a_direct_grant_and_a_live_state() {
    let t = hola().await;
    assert_eq!(
        t.host.identity_providers(),
        vec![("raidmgr/hola".to_owned(), "Hola".to_owned())]
    );
    let now = raidmgr_db::now_ms();
    let state =
        raidmgr_db::external_login::start(t.db.write_pool(), "raidmgr/hola", None, now, 60_000)
            .await
            .unwrap();
    let login = format!("/login?state={state}");

    // "Proponer" ni siquiera se puede conceder (D-85); en "nada" no vale.
    assert!(t.grant("write:identity", GrantMode::Propose).await.is_err());
    t.grant("write:identity", GrantMode::Deny).await.unwrap();
    let r = t
        .host
        .hook("raidmgr/hola", "GET", &login, vec![], vec![])
        .await
        .unwrap();
    assert_eq!(r.status, 403);

    // En directo, el plugin confirma la cuenta y manda al navegador a terminar en la web.
    t.grant("write:identity", GrantMode::Direct).await.unwrap();
    let r = t
        .host
        .hook("raidmgr/hola", "GET", &login, vec![], vec![])
        .await
        .unwrap();
    assert_eq!(r.status, 303);
    let location = r
        .headers
        .iter()
        .find(|(k, _)| k == "location")
        .map(|(_, v)| v.clone())
        .unwrap();
    let token = location
        .strip_prefix("/auth/external/finish?token=")
        .unwrap();
    let done = raidmgr_db::external_login::take(t.db.write_pool(), &state, token, now)
        .await
        .unwrap();
    assert_eq!(
        (
            done.provider.as_str(),
            done.account_id.as_str(),
            done.display_name.as_deref()
        ),
        ("raidmgr/hola", "hola-1", Some("Hola#1"))
    );

    // Un state ya usado (o inventado) no sirve.
    let r = t
        .host
        .hook("raidmgr/hola", "GET", &login, vec![], vec![])
        .await
        .unwrap();
    assert_eq!(r.status, 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn tight_limits_fail_cleanly() {
    let cfg = HostConfig {
        memory_limit_bytes: 64 * 1024,
        interactive_timeout: Duration::from_millis(50),
        ..HostConfig::default()
    };
    let t = TestHost::with_config(
        root().join("plugins-examples/hola/plugin.toml"),
        hola_wasm(),
        cfg,
    )
    .await
    .unwrap();
    // Con 64 KiB el componente no puede ni instanciarse: error, no pánico ni cuelgue.
    assert!(matches!(
        t.action("wave", None, None).await,
        Err(CallError::Failed(_))
    ));
}
