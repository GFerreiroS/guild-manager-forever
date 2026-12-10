//! Tests HTTP de extremo a extremo sobre el router real (sin red: `tower::ServiceExt::oneshot`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use raidmgr_db::characters::NewCharacter;
use raidmgr_db::{Actor, Db, characters, guild, now_ms, rosters, sessions, users};
use raidmgr_domain::roster::RosterSpec;
use raidmgr_domain::{AccountStatus, GuildRole, MgmtRole, Region, RoleSet};
use raidmgr_web::{AppState, WebConfig};
use tower::ServiceExt;

const ORIGIN: &str = "http://test.local";

struct App {
    router: Router,
    db: Db,
    _dir: tempfile::TempDir,
}

fn config() -> WebConfig {
    WebConfig {
        public_url: ORIGIN.to_owned(),
        region: "eu".to_owned(),
        guild_slug: "test".to_owned(),
        developers: WebConfig::new_developers(&["Dev#1".to_owned(), "NuevoDev".to_owned()]),
        session_ttl_days: 30,
        allowed_sizes: vec![10, 20, 40],
        materialize_weeks: 2,
        fallback_locale: "en".to_owned(),
        secret_key: Some(raidmgr_plugin_host::SecretKey::generate()),
        backup_dir: None,
    }
}

/// Usuarios de prueba: 1 = desarrollador, 2 = GM, 3 = miembro.
const NAMES: [&str; 3] = ["Dev#1", "Gm#2", "Member#3"];

/// Guild configurada, un desarrollador, un GM, un miembro y un roster.
async fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("t.db"), 2).await.unwrap();
    let actor = Actor::system();
    let mut tx = db.begin(&actor).await.unwrap();
    guild::save_settings(
        &mut tx,
        guild::SettingsInput {
            region: "eu".into(),
            guild_slug: "test".into(),
            guild_name: "Test".into(),
            ruleset_id: Some(2),
            timezone: "Europe/Madrid".into(),
            default_locale: "es".into(),
        },
    )
    .await
    .unwrap();
    guild::set_rank(&mut tx, 0, "GM", GuildRole::Gm)
        .await
        .unwrap();
    guild::set_rank(&mut tx, 2, "Raider", GuildRole::Member)
        .await
        .unwrap();
    let mut created = Vec::new();
    for name in NAMES {
        let hash = raidmgr_web::password::hash(format!("{name}-password"))
            .await
            .unwrap();
        created.push(
            users::register(
                &mut tx,
                name,
                Some(&hash),
                AccountStatus::Active,
                "password",
            )
            .await
            .unwrap(),
        );
    }
    let (gm, member) = (&created[1], &created[2]);
    for (name, rank, user) in [("Jefa", 0, gm.id), ("Raider", 2, member.id)] {
        let c = characters::create_manual(
            &mut tx,
            NewCharacter {
                region: Region::Eu,
                name: name.into(),
                surname: "Test".into(),
                class_id: Some(1),
                level: Some(60),
                rank_index: Some(rank),
            },
        )
        .await
        .unwrap();
        characters::request_claim(&mut tx, user, Region::Eu, name, "Test")
            .await
            .unwrap();
        characters::approve_claim(&mut tx, c.id).await.unwrap();
    }
    let r = rosters::create(
        &mut tx,
        RosterSpec {
            name: "Nucleo".into(),
            size: 10,
            min_tanks: 1,
            min_heals: 1,
        },
        &[10, 20, 40],
    )
    .await
    .unwrap();
    rosters::add_member(
        &mut tx,
        r.id,
        2,
        RoleSet::new(false, false, true).unwrap(),
        MgmtRole::Member,
    )
    .await
    .unwrap();
    tx.commit(&db).await.unwrap();
    let state = AppState {
        db: db.clone(),
        cfg: Arc::new(config()),
        host: Arc::new(raidmgr_plugin_host::Host::default()),
        limiter: Arc::default(),
    };
    App {
        router: raidmgr_web::router(state),
        db,
        _dir: dir,
    }
}

impl App {
    async fn session(&self, n: usize) -> String {
        let u = users::by_username(&self.db.read, NAMES[n - 1])
            .await
            .unwrap()
            .unwrap();
        sessions::create(self.db.write_pool(), u.id, now_ms(), 3_600_000)
            .await
            .unwrap()
    }

    async fn send(&self, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        (status, headers, String::from_utf8_lossy(&body).into_owned())
    }

    async fn get(
        &self,
        path: &str,
        token: Option<&str>,
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let mut b = Request::get(path);
        if let Some(t) = token {
            b = b.header(header::COOKIE, format!("rm_session={t}"));
        }
        self.send(b.body(Body::empty()).unwrap()).await
    }

    async fn post(
        &self,
        path: &str,
        token: Option<&str>,
        form: &str,
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let mut b = Request::post(path)
            .header(header::ORIGIN, ORIGIN)
            .header(header::HOST, "test.local")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if let Some(t) = token {
            b = b.header(header::COOKIE, format!("rm_session={t}"));
        }
        self.send(b.body(Body::from(form.to_owned())).unwrap())
            .await
    }
}

/// Rutas POST de `routes/mod.rs`, con los parámetros sustituidos por 1.
fn post_routes() -> Vec<String> {
    let src = include_str!("../src/routes/mod.rs");
    let mut out = Vec::new();
    for line in src.lines() {
        let line = line.trim();
        if !line.starts_with(".route(\"") || !line.contains("post(") {
            continue;
        }
        let path = line
            .trim_start_matches(".route(\"")
            .split('"')
            .next()
            .unwrap_or_default();
        let concrete: Vec<String> = path
            .split('/')
            .map(|seg| match seg {
                "{editor}" => "raidmgr".to_owned(),
                "{name}" => "demo".to_owned(),
                s if s.starts_with('{') => "1".to_owned(),
                s => s.to_owned(),
            })
            .collect();
        out.push(concrete.join("/"));
    }
    out
}

#[tokio::test]
async fn health_and_login_redirect() {
    let app = app().await;
    let (s, _, body) = app.get("/health", None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.starts_with("ok "));
    let (s, h, _) = app.get("/", None).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h.get(header::LOCATION).unwrap(), "/login");
    let (s, h, _) = app.get("/login", None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h.get(header::CONTENT_SECURITY_POLICY).is_some());
}

#[tokio::test]
async fn pages_render_for_every_role() {
    let app = app().await;
    for n in [1, 2, 3] {
        let t = app.session(n).await;
        for path in [
            "/",
            "/calendar",
            "/rosters",
            "/rosters/1",
            "/characters",
            "/guild",
            "/notifications",
            "/profile",
        ] {
            let (s, _, body) = app.get(path, Some(&t)).await;
            assert_eq!(s, StatusCode::OK, "{path} como {n}: {body}");
            assert!(body.contains("lang=\"es\""), "{path}: idioma de la guild");
        }
    }
    let gm = app.session(2).await;
    for path in [
        "/admin",
        "/admin/users",
        "/admin/guild",
        "/admin/characters",
        "/admin/instances",
        "/admin/audit",
        "/admin/view-as",
        "/admin/plugins",
        "/admin/marketplace",
    ] {
        let (s, _, body) = app.get(path, Some(&gm)).await;
        assert_eq!(s, StatusCode::OK, "{path}: {body}");
    }
    let member = app.session(3).await;
    for path in [
        "/admin/users",
        "/admin/guild",
        "/admin/audit",
        "/admin/plugins",
        "/admin/marketplace",
        "/admin/developers",
    ] {
        let (s, _, _) = app.get(path, Some(&member)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn view_as_rejects_every_write() {
    let app = app().await;
    let gm = app.session(2).await;
    let (s, _, body) = app.post("/admin/view-as", Some(&gm), "user_id=3").await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let routes = post_routes();
    assert!(
        routes.len() > 30,
        "se esperaban todas las rutas POST: {routes:?}"
    );
    for path in routes {
        // Sin sesión (entrar, registrarse, webhooks) o permitidas en ver como.
        if path == "/view-as/exit"
            || path == "/logout"
            || path == "/login"
            || path == "/register"
            || path.contains("/hook/")
            || path.starts_with("/auth/")
            || path.starts_with("/password/")
        {
            continue;
        }
        let (s, _, body) = app.post(&path, Some(&gm), "").await;
        assert_eq!(
            s,
            StatusCode::FORBIDDEN,
            "{path} debería ser de solo lectura en ver como"
        );
        assert!(body.contains("solo lectura"), "{path}: {body}");
    }
    // Leer sí se puede, y se ve como el miembro (sin administración).
    let (s, _, body) = app.get("/", Some(&gm)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("Member#3"));
    assert!(!body.contains("href=\"/admin\""));
    // Salir de ver como sí se permite y queda auditado.
    let (s, _, _) = app.post("/view-as/exit", Some(&gm), "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, body) = app.get("/admin/audit?action=view_as", Some(&gm)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("view_as.start") && body.contains("view_as.stop"));
}

#[tokio::test]
async fn view_as_only_downwards() {
    let app = app().await;
    let member = app.session(3).await;
    let (s, _, _) = app.post("/admin/view-as", Some(&member), "user_id=2").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // El GM no puede ver como el desarrollador.
    let gm = app.session(2).await;
    let dev = users::by_username(&app.db.read, "Dev#1")
        .await
        .unwrap()
        .unwrap();
    let (s, _, _) = app
        .post("/admin/view-as", Some(&gm), &format!("user_id={}", dev.id))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn csrf_rejects_foreign_origin() {
    let app = app().await;
    let gm = app.session(2).await;
    let req = Request::post("/rosters")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::HOST, "test.local")
        .header(header::COOKIE, format!("rm_session={gm}"))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("name=X&size=10"))
        .unwrap();
    let (s, _, _) = app.send(req).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn member_cannot_manage_but_gm_can() {
    let app = app().await;
    let member = app.session(3).await;
    let (s, _, _) = app
        .post("/rosters", Some(&member), "name=Otro&size=20")
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let gm = app.session(2).await;
    let (s, h, body) = app.post("/rosters", Some(&gm), "name=Otro&size=20").await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    assert_eq!(h.get(header::LOCATION).unwrap(), "/rosters/2");
}

#[tokio::test]
async fn htmx_errors_go_to_flash() {
    let app = app().await;
    let member = app.session(3).await;
    let req = Request::post("/rosters")
        .header(header::ORIGIN, ORIGIN)
        .header(header::COOKIE, format!("rm_session={member}"))
        .header("HX-Request", "true")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("name=X&size=10"))
        .unwrap();
    let (s, h, body) = app.send(req).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get("HX-Retarget").unwrap(), "#flash");
    assert!(body.contains("No tienes permiso"));
}

#[tokio::test]
async fn signup_and_lineup_flow() {
    let app = app().await;
    let gm = app.session(2).await;
    let (s, _, _) = app
        .post(
            "/rosters/1/events",
            Some(&gm),
            "starts_at=2030-01-02T21%3A00&duration_min=180&instance_id=99",
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "instancia inexistente");
    let (s, _, _) = app.post("/admin/instances/seed", Some(&gm), "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, h, body) = app
        .post(
            "/rosters/1/events",
            Some(&gm),
            "starts_at=2030-01-02T21%3A00&duration_min=180&instance_id=1",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let event = h
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let member = app.session(3).await;
    let (s, _, body) = app
        .post(
            &format!("{event}/signup"),
            Some(&member),
            "character_id=2&status=yes&role=dps",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    // Rol que no tiene en el roster: error del dominio en su idioma.
    let (s, _, body) = app
        .post(
            &format!("{event}/signup"),
            Some(&member),
            "character_id=2&status=yes&role=tank",
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("rol"), "{body}");
    let (s, _, body) = app
        .post(
            &format!("{event}/lineup"),
            Some(&gm),
            "character_id=2&role=dps",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let (s, _, body) = app.post(&format!("{event}/publish"), Some(&gm), "").await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let (s, _, body) = app.get(&format!("{event}/live"), Some(&member)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        body.contains("Raider Test") && body.contains("Faltan tanques"),
        "{body}"
    );
    let (_, _, body) = app.get("/notifications", Some(&member)).await;
    assert!(body.contains("Convocatoria publicada"), "{body}");
}

#[tokio::test]
async fn v1_returns_json() {
    let app = app().await;
    let (s, _, body) = app.get("/v1/me", None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(body.contains("\"error\":\"err-login\""), "{body}");
    let member = app.session(3).await;
    let (s, h, body) = app.get("/v1/rosters", Some(&member)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h.get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("application/json")
    );
    assert!(body.contains("Nucleo"));
    let (s, _, body) = app.get("/v1/events/999", Some(&member)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(body.contains("err-not-found"));
}

fn session_cookie(h: &axum::http::HeaderMap) -> Option<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| c.strip_prefix("rm_session="))
        .map(|c| c.split(';').next().unwrap_or_default().to_owned())
        .filter(|c| !c.is_empty())
}

#[tokio::test]
async fn register_waits_for_approval_then_logs_in() {
    let app = app().await;
    let (s, _, body) = app.get("/register", None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    // Reglas del registro.
    let (s, _, body) = app
        .post(
            "/register",
            None,
            "username=a&password=corta&password2=corta",
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (s, _, _) = app
        .post(
            "/register",
            None,
            "username=member%233&password=larga-de-sobra&password2=larga-de-sobra",
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "nombre repetido");
    let form = "username=Nueva&password=larga-de-sobra&password2=larga-de-sobra";
    let (s, h, body) = app.post("/register", None, form).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(session_cookie(&h).is_none(), "pendiente: sin sesión");
    // Pendiente: la contraseña es correcta pero no entra.
    let login = "username=nueva&password=larga-de-sobra";
    let (s, h, _) = app.post("/login", None, login).await;
    assert_eq!(s, StatusCode::OK);
    assert!(session_cookie(&h).is_none());
    // Un miembro no aprueba; el GM sí.
    let nueva = users::by_username(&app.db.read, "Nueva")
        .await
        .unwrap()
        .unwrap();
    let member = app.session(3).await;
    let path = format!("/admin/users/{}", nueva.id);
    let (s, _, _) = app.post(&path, Some(&member), "approve=1").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let gm = app.session(2).await;
    let (_, _, body) = app.get("/admin/users", Some(&gm)).await;
    assert!(body.contains("Nueva"), "{body}");
    let (s, _, _) = app.post(&path, Some(&gm), "approve=1").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    // Ahora entra (sin distinguir mayúsculas en el nombre).
    let (s, h, _) = app.post("/login", None, login).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let t = session_cookie(&h).unwrap();
    let (s, _, body) = app.get("/profile", Some(&t)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("Nueva"));
    // Contraseña incorrecta.
    let (s, h, _) = app
        .post("/login", None, "username=Nueva&password=no-es-esta-no")
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(session_cookie(&h).is_none());
}

#[tokio::test]
async fn developer_registration_is_active_at_once() {
    let app = app().await;
    let (s, h, body) = app
        .post(
            "/register",
            None,
            "username=nuevodev&password=larga-de-sobra&password2=larga-de-sobra",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let t = session_cookie(&h).unwrap();
    let (s, _, _) = app.get("/admin/developers", Some(&t)).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn pending_developer_is_approved_on_login() {
    let app = app().await;
    // Registrado como pendiente (p. ej. antes de estar en security.developers).
    let hash = raidmgr_web::password::hash("larga-de-sobra".into())
        .await
        .unwrap();
    let sys = Actor::system();
    let mut tx = app.db.begin(&sys).await.unwrap();
    users::register(
        &mut tx,
        "NuevoDev",
        Some(&hash),
        AccountStatus::Pending,
        "password",
    )
    .await
    .unwrap();
    tx.commit(&app.db).await.unwrap();
    let (s, h, _) = app
        .post("/login", None, "username=nuevodev&password=larga-de-sobra")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert!(session_cookie(&h).is_some());
    let u = users::by_username(&app.db.read, "NuevoDev")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(u.status, "active");
}

#[tokio::test]
async fn live_stream_needs_a_session_and_speaks_sse() {
    let app = app().await;
    let (s, h, _) = app.get("/live?path=/rosters", None).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h.get(header::LOCATION).unwrap(), "/login");
    let token = app.session(3).await;
    let req = Request::get("/live?path=%2Frosters%2F1")
        .header(header::COOKIE, format!("rm_session={token}"))
        .body(Body::empty())
        .unwrap();
    // El cuerpo no termina nunca: solo se miran las cabeceras.
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    // Las páginas avisan al JS de que son "en vivo".
    let (_, _, body) = app.get("/rosters", Some(&token)).await;
    assert!(body.contains("<main data-live>"));
}

#[tokio::test]
async fn too_many_failed_logins_are_throttled() {
    let app = app().await;
    for _ in 0..raidmgr_web::limiter::MAX_FAILURES {
        let (s, _, _) = app
            .post("/login", None, "username=Gm%232&password=mal-mal-mal")
            .await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    // Incluso con la contraseña buena, hay que esperar.
    let (s, h, _) = app
        .post("/login", None, "username=Gm%232&password=Gm%232-password")
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert!(session_cookie(&h).is_none());
    // Otra cuenta no se ve afectada.
    let (s, _, _) = app
        .post(
            "/login",
            None,
            "username=Member%233&password=Member%233-password",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn change_password_needs_the_current_one() {
    let app = app().await;
    let t = app.session(3).await;
    let (s, _, _) = app
        .post(
            "/profile/password",
            Some(&t),
            "current=mala&password=nueva-larga-1&password2=nueva-larga-1",
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, body) = app
        .post(
            "/profile/password",
            Some(&t),
            "current=Member%233-password&password=nueva-larga-1&password2=nueva-larga-1",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let (s, _, _) = app.get("/profile", Some(&t)).await;
    assert_eq!(s, StatusCode::OK, "la sesión actual sigue");
    let (s, _, _) = app
        .post("/login", None, "username=Member%233&password=nueva-larga-1")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
}

/// Simula lo que hace un plugin con la capacidad `identity` (el host llama a `complete`).
async fn external(app: &App, link: Option<i64>, account: &str) -> (String, String) {
    let now = now_ms();
    let state = raidmgr_db::external_login::start(app.db.write_pool(), "p/bnet", link, now, 60_000)
        .await
        .unwrap();
    let token = raidmgr_db::external_login::complete(
        app.db.write_pool(),
        "p/bnet",
        &state,
        account,
        Some("Thrall#1234"),
        now,
    )
    .await
    .unwrap();
    (state, token)
}

async fn finish(
    app: &App,
    state: &str,
    token: &str,
    session: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let cookie = match session {
        Some(t) => format!("rm_ext={state}; rm_session={t}"),
        None => format!("rm_ext={state}"),
    };
    let req = Request::get(format!("/auth/external/finish?token={token}"))
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    app.send(req).await
}

#[tokio::test]
async fn external_login_links_creates_pending_and_logs_in() {
    let app = app().await;
    // Sin plugin proveedor cargado no se puede empezar.
    let (s, _, _) = app.get("/auth/external/p/bnet", None).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);

    // Sin la cookie del navegador que lo empezó, el token no sirve.
    let (_, token) = external(&app, None, "1").await;
    let (s, _, _) = finish(&app, "otro-state", &token, None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Cuenta externa nueva: registro pendiente, sin sesión.
    let (state, token) = external(&app, None, "42").await;
    let (s, h, body) = finish(&app, &state, &token, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(session_cookie(&h).is_none());
    let nuevo = users::by_username(&app.db.read, "Thrall#1234")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(nuevo.status, "pending");
    // El token es de un solo uso.
    let (s, _, _) = finish(&app, &state, &token, None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Vincular a una cuenta existente (el miembro) y entrar después con ella.
    let member = users::by_username(&app.db.read, "Member#3")
        .await
        .unwrap()
        .unwrap();
    let t = app.session(3).await;
    let (state, token) = external(&app, Some(member.id), "77").await;
    let (s, h, _) = finish(&app, &state, &token, Some(&t)).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h.get(header::LOCATION).unwrap(), "/profile");
    let (state, token) = external(&app, None, "77").await;
    let (s, h, _) = finish(&app, &state, &token, None).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let t2 = session_cookie(&h).unwrap();
    let (_, _, body) = app.get("/v1/me", Some(&t2)).await;
    assert!(body.contains("Member#3"), "{body}");

    // La misma cuenta externa no se vincula a otro usuario.
    let gm = users::by_username(&app.db.read, "Gm#2")
        .await
        .unwrap()
        .unwrap();
    let (state, token) = external(&app, Some(gm.id), "77").await;
    let (s, _, _) = finish(&app, &state, &token, None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn portraits_fall_back_to_initials_and_revalidate() {
    let app = app().await;
    // Sin sesión, a la entrada.
    let (s, _, _) = app.get("/characters/1/portrait/avatar", None).await;
    assert_eq!(s, StatusCode::SEE_OTHER);

    let member = app.session(3).await;
    // Sin imagen del plugin: iniciales con el color de la clase, que se revalidan siempre.
    let (s, h, body) = app
        .get("/characters/1/portrait/avatar", Some(&member))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(h[header::CACHE_CONTROL], "private, no-cache");
    assert!(body.contains(">JT</text>"), "{body}");
    let etag = h[header::ETAG].to_str().unwrap().to_owned();
    let req = Request::get("/characters/1/portrait/avatar")
        .header(header::COOKIE, format!("rm_session={member}"))
        .header(header::IF_NONE_MATCH, &etag)
        .body(Body::empty())
        .unwrap();
    let (s, _, _) = app.send(req).await;
    assert_eq!(s, StatusCode::NOT_MODIFIED);

    // El banner de reserva no lleva iniciales: encima va el nombre.
    let (s, _, body) = app.get("/characters/1/portrait/inset", Some(&member)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("<rect") && !body.contains("<text"), "{body}");

    // Con imagen guardada, se sirve tal cual.
    let png: &[u8] = b"\x89PNG\r\n\x1a\nresto";
    let actor = Actor::system();
    let mut tx = app.db.begin(&actor).await.unwrap();
    characters::set_portrait(&mut tx, 1, raidmgr_domain::PortraitKind::Inset, png)
        .await
        .unwrap();
    tx.commit(&app.db).await.unwrap();
    let (s, h, _) = app.get("/characters/1/portrait/inset", Some(&member)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/png");
    assert_eq!(h[header::CACHE_CONTROL], "private, max-age=600");

    // Tipo o pj desconocidos.
    let (s, _, _) = app.get("/characters/1/portrait/main", Some(&member)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = app
        .get("/characters/999/portrait/avatar", Some(&member))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn guild_tab_lists_members_by_rank_with_filters() {
    let app = app().await;
    let actor = Actor::system();
    let mut tx = app.db.begin(&actor).await.unwrap();
    let mut ids = Vec::new();
    for (name, class_id) in [("Sacer", 5), ("Ida", 8)] {
        let c = characters::create_manual(
            &mut tx,
            NewCharacter {
                region: Region::Eu,
                name: name.into(),
                surname: "Fuera".into(),
                class_id: Some(class_id),
                level: Some(42),
                rank_index: None,
            },
        )
        .await
        .unwrap();
        ids.push(c.id);
    }
    characters::mark_left_guild(&mut tx, ids[1]).await.unwrap();
    tx.commit(&app.db).await.unwrap();

    let member = app.session(3).await;
    let (s, _, body) = app.get("/guild", Some(&member)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    // Por rango (los sin rango al final), y sin los que dejaron la guild.
    let (gm, raider, none) = (
        body.find(">GM</h2>").unwrap(),
        body.find(">Raider</h2>").unwrap(),
        body.find(">Sin rango</h2>").unwrap(),
    );
    assert!(gm < raider && raider < none, "{body}");
    assert!(body.contains(">Sacer</span>"), "{body}");
    assert!(!body.contains(">Ida</span>"), "{body}");

    let (_, _, body) = app.get("/guild?class=5", Some(&member)).await;
    assert!(
        body.contains(">Sacer</span>") && !body.contains(">Jefa</span>"),
        "{body}"
    );
    let (_, _, body) = app.get("/guild?q=jefa+te", Some(&member)).await;
    assert!(
        body.contains(">Jefa</span>") && !body.contains(">Sacer</span>"),
        "{body}"
    );
    let (_, _, body) = app.get("/guild?q=nadie", Some(&member)).await;
    assert!(body.contains("Nadie coincide"), "{body}");

    let (s, _, _) = app.get("/guild", None).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn home_offers_one_tap_answers_and_comes_back() {
    let app = app().await;
    let gm = app.session(2).await;
    let (s, _, _) = app.post("/admin/instances/seed", Some(&gm), "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let start = day_after_tomorrow_21h();
    let (s, h, body) = app
        .post(
            "/rosters/1/events",
            Some(&gm),
            &format!("starts_at={start}&duration_min=180&instance_id=1"),
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let event = h
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();

    // El miembro (pj 2, solo dps) ve la raid sin responder con "Voy" y "No puedo".
    let member = app.session(3).await;
    let (_, _, body) = app.get("/", Some(&member)).await;
    assert!(body.contains("answer-card"), "{body}");
    assert!(body.contains("name=\"role\" value=\"dps\""), "{body}");
    assert!(body.contains("No puedo"), "{body}");

    // Responde desde el inicio y vuelve al inicio; ya no le pregunta.
    let (s, h, body) = app
        .post(
            &format!("{event}/signup"),
            Some(&member),
            "character_id=2&status=yes&role=dps&back=%2F",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    assert_eq!(h[header::LOCATION], "/");
    let (_, _, body) = app.get("/", Some(&member)).await;
    assert!(!body.contains("answer-card"), "{body}");

    // Un "back" a otro sitio se ignora.
    let (_, h, _) = app
        .post(
            &format!("{event}/signup"),
            Some(&member),
            "character_id=2&status=no&back=%2F%2Fevil.example",
        )
        .await;
    assert_eq!(h[header::LOCATION], event.as_str());
}

/// Pasado mañana a las 21:00, en el formato del formulario (`YYYY-MM-DDTHH:MM`).
fn day_after_tomorrow_21h() -> String {
    let in_two_days = jiff::Timestamp::now()
        .checked_add(jiff::SignedDuration::from_hours(48))
        .unwrap();
    let d = jiff::tz::TimeZone::UTC.to_datetime(in_two_days).date();
    format!("{d}T21%3A00")
}

#[tokio::test]
async fn gm_switches_permissions_per_rank() {
    let app = app().await;
    let gm = app.session(2).await;
    let member = app.session(3).await;

    // Página de permisos: solo el GM, con los rangos y los cargos de roster.
    let (s, _, _) = app.get("/admin/permissions", Some(&member)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, body) = app
        .get("/admin/permissions?subject=rank-2", Some(&gm))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body.contains("Personajes de la guild"), "{body}");
    assert!(body.contains("RL de un roster"), "{body}");
    let (_, _, body) = app
        .get("/admin/permissions?subject=rank-0", Some(&gm))
        .await;
    assert!(body.contains("El GM lo puede todo"), "{body}");

    // Por defecto, un Raider ve la pestaña Guild.
    let (s, _, body) = app.get("/", Some(&member)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains(r#"href="/guild""#), "{body}");

    // El GM se la quita: desaparece del menú y la página dice que no.
    let (s, _, _) = app
        .post(
            "/admin/permissions",
            Some(&gm),
            "subject=rank-2&area=guild&field=view",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, _, body) = app.get("/", Some(&member)).await;
    assert!(!body.contains(r#"href="/guild""#), "{body}");
    let (s, _, _) = app.get("/guild", Some(&member)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, _, body) = app
        .get("/admin/permissions?subject=rank-2", Some(&gm))
        .await;
    assert!(body.contains("cambiado"), "{body}");

    // Y le da aprobar cuentas nuevas.
    let (s, _, _) = app
        .post(
            "/admin/permissions",
            Some(&gm),
            "subject=rank-2&area=users&field=edit&on=on",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, _) = app.get("/admin/users", Some(&member)).await;
    assert_eq!(s, StatusCode::OK);

    // El rango 0 (GM) no se toca; un miembro no puede cambiar permisos.
    let (s, _, _) = app
        .post(
            "/admin/permissions",
            Some(&gm),
            "subject=rank-0&area=users&field=edit",
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = app
        .post(
            "/admin/permissions",
            Some(&member),
            "subject=rank-2&area=guild&field=view&on=on",
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Volver a los valores por defecto.
    let (s, _, _) = app
        .post("/admin/permissions/reset", Some(&gm), "subject=rank-2")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, _) = app.get("/guild", Some(&member)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = app.get("/admin/users", Some(&member)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn gm_decides_who_sees_and_uses_each_plugin() {
    let app = app().await;
    let actor = Actor::system();
    let mut tx = app.db.begin(&actor).await.unwrap();
    raidmgr_db::plugins::register(
        &mut tx,
        "acme/dkp",
        "1.0.0",
        "1.0",
        "00",
        &serde_json::json!({"plugin": {"name": "DKP", "description": "Puntos de la guild"}}),
        &[],
        &[],
    )
    .await
    .unwrap();
    tx.commit(&app.db).await.unwrap();
    let gm = app.session(2).await;
    let member = app.session(3).await;

    // Apartado de plugins: cada rango con Ver y Usar; el GM, siempre.
    let (s, _, body) = app.get("/admin/permissions?view=plugins", Some(&gm)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body.contains(">DKP<") && body.contains("Raider"), "{body}");
    assert!(body.contains("Siempre"), "{body}");

    // Por defecto el Raider puede pulsar sus botones (el plugin no está cargado: no disponible).
    let (s, _, _) = app
        .post("/plugins/acme/dkp/action", Some(&member), "action_id=x")
        .await;
    assert_ne!(s, StatusCode::FORBIDDEN);

    // Solo ver: ya no puede usarlo.
    let (s, _, _) = app
        .post(
            "/admin/permissions/plugin",
            Some(&gm),
            "subject=rank-2&plugin=acme%2Fdkp&field=use",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, _) = app
        .post("/plugins/acme/dkp/action", Some(&member), "action_id=x")
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, _, body) = app
        .get("/admin/permissions?view=plugins&plugin=acme/dkp", Some(&gm))
        .await;
    assert!(body.contains("cambiado"), "{body}");

    // Un plugin que no existe o el rango del GM no se tocan.
    let (s, _, _) = app
        .post(
            "/admin/permissions/plugin",
            Some(&gm),
            "subject=rank-2&plugin=nadie%2Fnada&field=use",
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = app
        .post(
            "/admin/permissions/plugin",
            Some(&gm),
            "subject=rank-0&plugin=acme%2Fdkp&field=view",
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Restablecer el plugin no toca los permisos de la web, y viceversa.
    let (s, _, _) = app
        .post(
            "/admin/permissions",
            Some(&gm),
            "subject=rank-2&area=guild&field=view",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, _) = app
        .post(
            "/admin/permissions/plugin/reset",
            Some(&gm),
            "plugin=acme%2Fdkp",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, _) = app
        .post("/plugins/acme/dkp/action", Some(&member), "action_id=x")
        .await;
    assert_ne!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = app.get("/guild", Some(&member)).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "la web sigue cambiada");
}

/// Token de un enlace de contraseña que aparece en una página.
fn reset_token(body: &str) -> String {
    let i = body.find("/password/reset/").expect("enlace en la página") + "/password/reset/".len();
    body[i..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect()
}

#[tokio::test]
async fn officer_link_lets_someone_without_email_set_a_new_password() {
    let app = app().await;
    let gm = app.session(2).await;
    let member = app.session(3).await;
    let member_id = users::by_username(&app.db.read, "Member#3")
        .await
        .unwrap()
        .unwrap()
        .id;
    // Sin plugin de correo: "he olvidado la contraseña" manda a un oficial.
    let (s, _, body) = app.get("/password/forgot", None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        body.contains("officer") && !body.contains("name=\"who\""),
        "{body}"
    );
    let (s, _, body) = app.post("/password/forgot", None, "who=Member%233").await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        !body.contains("/password/reset/"),
        "nunca se enseña un enlace aquí"
    );

    // Un miembro no puede crear enlaces; el GM no puede crearlo para el desarrollador.
    let form = format!("user={member_id}");
    let (s, _, _) = app
        .post("/admin/users/reset-link", Some(&member), &form)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let dev_id = users::by_username(&app.db.read, "Dev#1")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (s, _, _) = app
        .post(
            "/admin/users/reset-link",
            Some(&gm),
            &format!("user={dev_id}"),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // El GM crea el enlace del miembro.
    let (s, _, body) = app.post("/admin/users/reset-link", Some(&gm), &form).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let token = reset_token(&body);
    assert_eq!(token.len(), 64);
    let url = format!("/password/reset/{token}");
    let (s, _, body) = app.get(&url, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("name=\"password2\""), "{body}");

    // Contraseñas distintas: se queda en el formulario y el enlace sigue valiendo.
    let (s, _, _) = app
        .post(&url, None, "password=nueva-larga-1&password2=otra-cosa-22")
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, h, _) = app
        .post(&url, None, "password=nueva-larga-1&password2=nueva-larga-1")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert!(session_cookie(&h).is_some(), "entra directamente");

    // Sus otras sesiones se cierran, la contraseña nueva vale y el enlace ya no.
    let (s, _, _) = app.get("/profile", Some(&member)).await;
    assert_ne!(s, StatusCode::OK);
    let (s, _, _) = app
        .post("/login", None, "username=Member%233&password=nueva-larga-1")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, body) = app.get(&url, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        body.contains("/password/forgot"),
        "pide otro enlace: {body}"
    );
    let (s, _, body) = app
        .get("/admin/audit?action=user.password", Some(&gm))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("user.password_reset_link"), "{body}");
}

#[tokio::test]
async fn email_is_optional_unique_and_checked() {
    let app = app().await;
    let member = app.session(3).await;
    let gm = app.session(2).await;
    let (s, _, _) = app
        .post("/profile/email", Some(&member), "email=no-vale")
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = app
        .post("/profile/email", Some(&member), "email=+Ana%40Guild.es+")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, _, body) = app.get("/profile", Some(&member)).await;
    assert!(body.contains("value=\"Ana@Guild.es\""), "{body}");
    // Otra cuenta no puede usar el mismo (sin distinguir mayúsculas).
    let (s, _, _) = app
        .post("/profile/email", Some(&gm), "email=ana%40guild.es")
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Vacío lo quita.
    let (s, _, _) = app.post("/profile/email", Some(&member), "email=").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    // Al registrarse también se puede dar.
    let (s, _, body) = app
        .post(
            "/register",
            None,
            "username=Nueva&password=nueva-larga-1&password2=nueva-larga-1&email=nueva%40guild.es",
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let id = users::by_username(&app.db.read, "Nueva")
        .await
        .unwrap()
        .unwrap()
        .id;
    assert_eq!(
        users::email(&app.db.read, id).await.unwrap().as_deref(),
        Some("nueva@guild.es")
    );
}

#[tokio::test]
async fn gm_adds_and_removes_marketplaces() {
    let app = app().await;
    let gm = app.session(2).await;
    // Sin credenciales en la URL ni transportes raros.
    for bad in [
        "url=https%3A%2F%2Fuser%3Atoken%40github.com%2Fa%2Fb",
        "url=ext%3A%3Ash+-c+id",
        "url=file%3A%2F%2F%2Fsrv%2Frepo",
    ] {
        let (s, _, body) = app.post("/admin/marketplace", Some(&gm), bad).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {body}");
        assert!(body.contains("URL no es válida"), "{body}");
    }
    let url = "url=https%3A%2F%2Fgit.example.com%2Fguild%2Fplugins.git";
    let (s, h, body) = app.post("/admin/marketplace", Some(&gm), url).await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    assert_eq!(h.get(header::LOCATION).unwrap(), "/admin/marketplace");
    // Sin host de plugins la descarga falla: se guarda el error y se enseña.
    let (s, _, body) = app.get("/admin/marketplace", Some(&gm)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        body.contains("https://git.example.com/guild/plugins.git")
            && body.contains("No se pudo descargar"),
        "{body}"
    );
    let (s, _, body) = app.post("/admin/marketplace", Some(&gm), url).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("ya está añadido"), "{body}");
    // Un miembro no puede tocarlos.
    let member = app.session(3).await;
    let (s, _, _) = app
        .post("/admin/marketplace/1/remove", Some(&member), "")
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = app.post("/admin/marketplace/1/remove", Some(&gm), "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, _, body) = app.get("/admin/marketplace", Some(&gm)).await;
    assert!(!body.contains("git.example.com"), "{body}");
}

#[tokio::test]
async fn gm_uninstalls_a_plugin_and_can_purge_its_data() {
    let app = app().await;
    let actor = Actor::system();
    let mut tx = app.db.begin(&actor).await.unwrap();
    raidmgr_db::plugins::register(
        &mut tx,
        "acme/dkp",
        "1.0.0",
        "1.0",
        "00",
        &serde_json::json!({"plugin": {"name": "DKP"}}),
        &["guild".to_owned()],
        &[],
    )
    .await
    .unwrap();
    raidmgr_db::plugins::set_config(
        &mut tx,
        "acme/dkp",
        None,
        true,
        &serde_json::json!({"a": 1}),
    )
    .await
    .unwrap();
    tx.commit(&app.db).await.unwrap();
    let (member, gm) = (app.session(3).await, app.session(2).await);
    let (s, _, _) = app
        .post("/admin/plugins/acme/dkp/uninstall", Some(&member), "")
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, body) = app.get("/admin/plugins/acme/dkp", Some(&gm)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("Desinstalar"), "{body}");
    let (s, h, body) = app
        .post("/admin/plugins/acme/dkp/uninstall", Some(&gm), "purge=1")
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    assert_eq!(h.get(header::LOCATION).unwrap(), "/admin/plugins");
    let (s, _, _) = app.get("/admin/plugins/acme/dkp", Some(&gm)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, _, body) = app.get("/admin/plugins", Some(&gm)).await;
    assert!(!body.contains("acme/dkp"), "{body}");
    let configs = raidmgr_db::plugins::configs(&app.db.read, "acme/dkp")
        .await
        .unwrap();
    assert_eq!(configs.len(), 0, "borrar datos");
    let (s, _, _) = app
        .post("/admin/plugins/acme/dkp/uninstall", Some(&gm), "")
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
