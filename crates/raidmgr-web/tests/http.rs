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
        "/proposals",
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
