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
    // Con la escritura en "nada", el aviso no se crea (y la acción no falla).
    t.grant("write:notifications", GrantMode::Deny)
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
    let unread = raidmgr_db::notifications::unread_count(&t.db.read, user)
        .await
        .unwrap();
    assert_eq!(unread, 0);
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

    // En "nada" no vale.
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

#[tokio::test(flavor = "multi_thread")]
async fn portraits_are_checked_and_follow_the_grant() {
    use raidmgr_domain::PortraitKind;
    let t = hola().await;
    let c = t.character("Ana", "Perez").await.unwrap();
    let id = c.to_string();

    // Con concesión directa se guarda (y repetir la misma imagen no audita otra vez).
    t.action("portrait", Some(&id), None).await.unwrap();
    t.action("portrait", Some(&id), None).await.unwrap();
    let p = raidmgr_db::characters::portrait(&t.db.read, c, PortraitKind::Avatar)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(p.mime, "image/png");
    let audits = raidmgr_db::audit::search(
        &t.db.read,
        &raidmgr_db::audit::AuditFilter {
            entity_kind: Some("character".into()),
            entity_id: Some(c.to_string()),
            action_prefix: Some("character.portrait".into()),
            limit: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .len();
    assert_eq!(audits, 1);

    // El host mira el contenido, no lo que diga el plugin: un SVG se rechaza.
    assert!(matches!(
        t.action("portrait-svg", Some(&id), None).await,
        Err(CallError::Failed(_))
    ));

    // En "nada" no se guarda.
    let other = t.character("Bea", "Lopez").await.unwrap();
    t.grant("write:characters", GrantMode::Deny).await.unwrap();
    t.action("portrait", Some(&other.to_string()), None)
        .await
        .unwrap();
    assert!(
        raidmgr_db::characters::portrait(&t.db.read, other, PortraitKind::Avatar)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn plugin_texts_translate_its_notifications() {
    let t = hola().await;
    let key = "plugin-raidmgr-hola-waved";
    assert_eq!(
        t.host.plugin_text("es", key, &[]).as_deref(),
        Some("¡Te han saludado desde el plugin Hola!")
    );
    // Sin textos en ese idioma, en inglés.
    assert_eq!(
        t.host.plugin_text("fr", key, &[]).as_deref(),
        Some("You were waved at by the Hola plugin!")
    );
    // Ni claves de otros plugins ni las del core.
    assert_eq!(t.host.plugin_text("es", "plugin-otro-x-waved", &[]), None);
    assert_eq!(
        t.host.plugin_text("es", "notif-lineup-published", &[]),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn config_merges_the_roster_over_the_global_one() {
    let t = hola().await;
    let roster = {
        let actor = raidmgr_db::Actor::system();
        let mut tx = t.db.begin(&actor).await.unwrap();
        let r = raidmgr_db::rosters::create(
            &mut tx,
            raidmgr_domain::roster::RosterSpec {
                name: "Nucleo".into(),
                size: 10,
                min_tanks: 1,
                min_heals: 1,
            },
            &[10, 20, 40],
        )
        .await
        .unwrap();
        tx.commit(&t.db).await.unwrap();
        r.id
    };
    t.set_config(&serde_json::json!({"a": 1, "b": 2}))
        .await
        .unwrap();
    t.set_roster_config(Some(roster), true, &serde_json::json!({"b": 3}))
        .await
        .unwrap();
    let last = || async {
        let v = raidmgr_db::plugins::kv_get(&t.db.read, "raidmgr/hola", "last-config")
            .await
            .unwrap()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&v).unwrap()
    };
    t.action("config", Some(&roster.to_string()), None)
        .await
        .unwrap();
    assert_eq!(last().await, serde_json::json!({"a": 1, "b": 3}));
    t.action("config", None, None).await.unwrap();
    assert_eq!(last().await, serde_json::json!({"a": 1, "b": 2}));
}

/// Repositorio git local (file://) con un catálogo: hola 0.2.0, que pide una escritura más, y
/// una carpeta rota.
fn marketplace_repo(dir: &std::path::Path) -> String {
    let repo = dir.join("repo");
    let hola = repo.join("dist/raidmgr__hola");
    std::fs::create_dir_all(&hola).unwrap();
    std::fs::write(
        repo.join("marketplace.toml"),
        "[marketplace]\nname = \"Pruebas\"\ndescription = \"Catálogo local\"\n",
    )
    .unwrap();
    let manifest = std::fs::read_to_string(root().join("plugins-examples/hola/plugin.toml"))
        .unwrap()
        .replace("version = \"0.1.0\"", "version = \"0.2.0\"")
        .replace(
            "write = [\"notifications\", \"identity\", \"characters\"]",
            "write = [\"notifications\", \"identity\", \"characters\", \"email\"]",
        );
    assert!(manifest.contains("0.2.0") && manifest.contains("\"email\""));
    std::fs::write(hola.join("plugin.toml"), manifest).unwrap();
    std::fs::copy(hola_wasm(), hola.join("hola.wasm")).unwrap();
    std::fs::create_dir_all(repo.join("dist/rota")).unwrap();
    std::fs::write(repo.join("dist/rota/plugin.toml"), "no es toml [").unwrap();
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "catálogo"]);
    format!("file://{}", repo.display())
}

#[tokio::test(flavor = "multi_thread")]
async fn marketplace_installs_and_updates_without_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let url = marketplace_repo(tmp.path());
    let cfg = HostConfig {
        marketplace_dir: tmp.path().join("markets"),
        allow_local_marketplaces: true,
        ..HostConfig::default()
    };
    let t = TestHost::with_config(
        root().join("plugins-examples/hola/plugin.toml"),
        hola_wasm(),
        cfg,
    )
    .await
    .unwrap();
    assert!(t.host.catalog(7).unwrap().is_none(), "sin descargar");
    assert!(matches!(
        t.host
            .fetch_marketplace(7, "https://user:pw@example.com/a/b")
            .await,
        Err(raidmgr_plugin_host::MarketError::BadUrl)
    ));
    let cat = t.host.fetch_marketplace(7, &url).await.unwrap();
    assert_eq!(cat.name.as_deref(), Some("Pruebas"));
    assert_eq!(cat.entries.len(), 1);
    assert_eq!(cat.entries[0].manifest.plugin.version, "0.2.0");
    assert_eq!(cat.broken.len(), 1, "{:?}", cat.broken);
    // Volver a descargar sustituye la copia.
    t.host.fetch_marketplace(7, &url).await.unwrap();
    assert!(matches!(
        t.host.install(7, "rota").await,
        Err(raidmgr_plugin_host::MarketError::NotInCatalog)
    ));
    assert!(matches!(
        t.host.install(7, "../../etc").await,
        Err(raidmgr_plugin_host::MarketError::NotInCatalog)
    ));

    // Actualizar hola 0.1.0 → 0.2.0 en caliente: sigue activo y el permiso nuevo, denegado.
    assert_eq!(
        t.host.install(7, "raidmgr__hola").await.unwrap(),
        "raidmgr/hola"
    );
    let row = raidmgr_db::plugins::get(&t.db.read, "raidmgr/hola")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((row.version.as_str(), row.enabled), ("0.2.0", true));
    let grants = raidmgr_db::plugins::grants(&t.db.read, "raidmgr/hola")
        .await
        .unwrap();
    let mode = |cap: &str| {
        grants
            .iter()
            .find(|g| g.capability == cap && g.roster_id.is_none())
            .map(|g| g.mode.clone())
    };
    assert_eq!(mode("write:email").as_deref(), Some("deny"));
    assert_eq!(
        mode("write:characters").as_deref(),
        Some("direct"),
        "lo ya concedido se queda"
    );
    let c = t.character("Ana", "Luz").await.unwrap();
    assert!(t.render(Slot::CharacterPage, c, "es").await.is_some());

    t.host.forget_marketplace(7).unwrap();
    assert!(t.host.catalog(7).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn uninstall_unloads_and_reinstall_starts_from_scratch() {
    let tmp = tempfile::tempdir().unwrap();
    let url = marketplace_repo(tmp.path());
    let cfg = HostConfig {
        marketplace_dir: tmp.path().join("markets"),
        allow_local_marketplaces: true,
        ..HostConfig::default()
    };
    let t = TestHost::with_config(
        root().join("plugins-examples/hola/plugin.toml"),
        hola_wasm(),
        cfg,
    )
    .await
    .unwrap();
    t.set_config(&serde_json::json!({"saludo": "hola"}))
        .await
        .unwrap();
    let actor = raidmgr_db::Actor::system();
    let mut tx = t.db.begin(&actor).await.unwrap();
    raidmgr_db::plugins::uninstall(&mut tx, "raidmgr/hola", false)
        .await
        .unwrap();
    tx.commit(&t.db).await.unwrap();
    t.host.uninstall("raidmgr/hola").await.unwrap();

    assert_eq!(t.host.loaded(), Vec::<String>::new());
    let c = t.character("Ana", "Luz").await.unwrap();
    assert!(t.render(Slot::CharacterPage, c, "es").await.is_none());
    assert!(
        raidmgr_db::plugins::get(&t.db.read, "raidmgr/hola")
            .await
            .unwrap()
            .is_none()
    );
    let ids: Vec<String> = raidmgr_db::plugins::list(&t.db.read)
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, Vec::<String>::new());
    let caps: Vec<String> = raidmgr_db::plugins::grants(&t.db.read, "raidmgr/hola")
        .await
        .unwrap()
        .into_iter()
        .map(|g| g.capability)
        .collect();
    assert_eq!(caps, Vec::<String>::new());
    // Sin "borrar datos", la configuración se queda.
    assert_eq!(
        raidmgr_db::plugins::configs(&t.db.read, "raidmgr/hola")
            .await
            .unwrap()
            .len(),
        1
    );
    // Desinstalar dos veces: no existe.
    let mut tx = t.db.begin(&actor).await.unwrap();
    assert!(
        raidmgr_db::plugins::uninstall(&mut tx, "raidmgr/hola", false)
            .await
            .is_err()
    );
    drop(tx);

    // Reinstalar desde el marketplace: desactivado, lecturas sí, escrituras en "nada" salvo
    // identity (D-104).
    t.host.fetch_marketplace(1, &url).await.unwrap();
    t.host.install(1, "raidmgr__hola").await.unwrap();
    let row = raidmgr_db::plugins::get(&t.db.read, "raidmgr/hola")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((row.version.as_str(), row.enabled), ("0.2.0", false));
    let grants = raidmgr_db::plugins::grants(&t.db.read, "raidmgr/hola")
        .await
        .unwrap();
    assert!(
        grants.iter().all(|g| (g.mode == "direct")
            == (g.capability.starts_with("read:") || g.capability == "write:identity")),
        "{grants:?}"
    );
    assert!(t.host.loaded().contains(&"raidmgr/hola".to_owned()));
}

/// Pj de la guild con id de Blizzard (como lo deja la sincronización).
async fn synced(t: &TestHost, name: &str, blizzard_id: i64) -> i64 {
    let actor = raidmgr_db::Actor::system();
    let mut tx = t.db.begin(&actor).await.unwrap();
    let id = raidmgr_db::characters::sync_guild_member(
        &mut tx,
        raidmgr_db::characters::GuildMemberSync {
            region: raidmgr_domain::Region::Eu,
            name: name.into(),
            surname: "Luz".into(),
            blizzard_id: Some(blizzard_id),
            class_id: Some(1),
            level: Some(60),
            rank_index: 3,
        },
    )
    .await
    .unwrap();
    tx.commit(&t.db).await.unwrap();
    id
}

async fn owner(t: &TestHost, character: i64) -> (Option<i64>, String, Option<String>) {
    let c = raidmgr_db::characters::get(&t.db.read, character)
        .await
        .unwrap()
        .unwrap();
    (c.user_id, c.claim_status, c.claim_method)
}

async fn login_with_chars(t: &TestHost, chars: &str) {
    let state = raidmgr_db::external_login::start(
        t.db.write_pool(),
        "raidmgr/hola",
        None,
        raidmgr_db::now_ms(),
        60_000,
    )
    .await
    .unwrap();
    let r = t
        .host
        .hook(
            "raidmgr/hola",
            "GET",
            &format!("/login?state={state}&chars={chars}"),
            vec![],
            vec![],
        )
        .await
        .unwrap();
    assert_eq!(r.status, 303);
}

#[tokio::test(flavor = "multi_thread")]
async fn account_characters_are_claimed_when_the_account_is_active() {
    use raidmgr_domain::AccountStatus;
    let t = hola().await;
    let ana = synced(&t, "Ana", 100).await;
    let bea = synced(&t, "Bea", 200).await;
    let otro = synced(&t, "Otro", 300).await;
    let actor = raidmgr_db::Actor::system();
    let mut tx = t.db.begin(&actor).await.unwrap();
    // Otro ya es de alguien: no se toca.
    let other =
        raidmgr_db::users::register(&mut tx, "otra", None, AccountStatus::Active, "password")
            .await
            .unwrap();
    raidmgr_db::characters::claim_bnet(&mut tx, other.id, otro)
        .await
        .unwrap();
    // Registro con Battle.net pendiente de aprobación, con la cuenta ya vinculada.
    let user = raidmgr_db::users::register(
        &mut tx,
        "hola",
        None,
        AccountStatus::Pending,
        "raidmgr/hola",
    )
    .await
    .unwrap();
    raidmgr_db::users::link_identity(&mut tx, user.id, "raidmgr/hola", "hola-1", None)
        .await
        .unwrap();
    tx.commit(&t.db).await.unwrap();

    // Pendiente: se guarda la lista, pero no se reclama nada. 999 no está en la guild.
    login_with_chars(&t, "100,300,999").await;
    assert_eq!(owner(&t, ana).await, (None, "unclaimed".into(), None));

    // Al aprobarla, se reclaman solos (método bnet); el de otra persona, no.
    let mut tx = t.db.begin(&actor).await.unwrap();
    raidmgr_db::users::decide(&mut tx, user.id, true)
        .await
        .unwrap();
    tx.commit(&t.db).await.unwrap();
    assert_eq!(
        owner(&t, ana).await,
        (Some(user.id), "approved".into(), Some("bnet".into()))
    );
    assert_eq!(owner(&t, otro).await.0, Some(other.id));
    assert_eq!(owner(&t, bea).await.0, None);

    // Ya activa: un pj nuevo en la cuenta se reclama en el mismo login.
    login_with_chars(&t, "100,200").await;
    assert_eq!(owner(&t, bea).await.0, Some(user.id));

    // Sin la concesión de identidad, el plugin no puede decirlo.
    t.grant("write:identity", GrantMode::Deny).await.unwrap();
    assert_eq!(t.host.identity_providers(), Vec::<(String, String)>::new());
}
