//! Rutas.

pub mod admin;
pub mod auth;
pub mod calendar;
pub mod characters;
pub mod events;
pub mod guild;
pub mod home;
pub mod live;
pub mod marketplace;
pub mod me;
pub mod password;
pub mod plugins;
pub mod rosters;
pub mod v1;

use axum::Router;
use axum::routing::{get, post};

use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/assets/{*path}", get(crate::assets::serve))
        // Login
        .route("/login", get(auth::login_page).post(auth::login))
        .route("/register", get(auth::register_page).post(auth::register))
        .route("/auth/external/finish", get(auth::external_finish))
        .route("/auth/external/{editor}/{name}", get(auth::external_start))
        .route("/logout", post(auth::logout))
        .route("/password/forgot", get(password::forgot_page).post(password::forgot))
        .route("/password/reset/{token}", get(password::reset_page).post(password::reset))
        .route("/setup", get(home::setup))
        // Tiempo real
        .route("/live", get(live::stream))
        // Inicio y calendario
        .route("/", get(home::home))
        .route("/calendar", get(calendar::calendar))
        // Rosters
        .route("/rosters", get(rosters::list).post(rosters::create))
        .route("/rosters/{id}", get(rosters::detail).post(rosters::update))
        .route("/rosters/{id}/archive", post(rosters::archive))
        .route("/rosters/{id}/members", post(rosters::add_member))
        .route("/rosters/{id}/members/{cid}/remove", post(rosters::remove_member))
        .route("/rosters/{id}/members/{cid}/mgmt", post(rosters::set_mgmt))
        .route("/rosters/{id}/members/{cid}/roles", post(rosters::set_roles))
        .route("/rosters/{id}/series", post(rosters::create_series))
        .route("/rosters/{id}/series/{sid}/archive", post(rosters::archive_series))
        .route("/rosters/{id}/events", post(rosters::create_event))
        // Eventos
        .route("/events/{id}", get(events::detail))
        .route("/events/{id}/live", get(events::live))
        .route("/events/{id}/edit", post(events::edit))
        .route("/events/{id}/cancel", post(events::cancel))
        .route("/events/{id}/signup", post(events::signup))
        .route("/events/{id}/lineup", post(events::lineup_add))
        .route("/events/{id}/lineup/{cid}/remove", post(events::lineup_remove))
        .route("/events/{id}/lineup/{cid}/role", post(events::lineup_role))
        .route("/events/{id}/lineup/{cid}/attendance", post(events::attendance))
        .route("/events/{id}/loan/{cid}", post(events::loan_answer))
        .route("/events/{id}/publish", post(events::publish))
        // Personajes
        .route("/guild", get(guild::list))
        .route("/characters", get(characters::mine))
        .route("/characters/claim", post(characters::claim))
        .route("/characters/search", get(characters::search))
        .route("/characters/{id}", get(characters::detail))
        .route("/characters/{id}/portrait/{kind}", get(characters::portrait))
        // Avisos y perfil
        .route("/notifications", get(me::notifications))
        .route("/notifications/read", post(me::mark_read))
        .route("/profile", get(me::profile).post(me::save_profile))
        .route("/profile/password", post(me::change_password))
        .route("/profile/email", post(me::set_email))
        .route("/profile/accounts/{editor}/{name}/unlink", post(me::unlink_account))
        .route("/profile/export", get(me::export))
        .route("/profile/delete", post(me::delete))
        // Administración
        .route("/admin", get(admin::index))
        .route("/admin/guild", get(admin::guild).post(admin::save_guild))
        .route("/admin/guild/ranks", post(admin::save_rank))
        .route(
            "/admin/permissions",
            get(admin::permissions_page).post(admin::save_permission),
        )
        .route("/admin/permissions/reset", post(admin::reset_permissions))
        .route("/admin/permissions/plugin", post(admin::save_plugin_permission))
        .route(
            "/admin/permissions/plugin/reset",
            post(admin::reset_plugin_permissions),
        )
        .route("/admin/users", get(admin::users))
        .route("/admin/users/{id}", post(admin::decide_user))
        .route("/admin/users/reset-link", post(admin::reset_link))
        .route("/admin/characters", get(admin::characters).post(admin::create_character))
        .route("/admin/characters/{id}/claim", post(admin::decide_claim))
        .route("/admin/characters/{id}/rank", post(admin::character_rank))
        .route("/admin/characters/{id}/left", post(admin::character_left))
        .route("/admin/instances", get(admin::instances).post(admin::save_instance))
        .route("/admin/instances/seed", post(admin::seed_instances))
        .route("/admin/instances/{id}/bosses", post(admin::save_boss))
        .route("/admin/lockouts", post(admin::record_lockout))
        .route("/admin/audit", get(admin::audit))
        .route("/admin/view-as", get(admin::view_as_page).post(admin::view_as_start))
        .route("/view-as/exit", post(admin::view_as_exit))
        .route("/admin/developers", get(admin::developers))
        .route("/admin/plugins", get(plugins::list))
        .route("/admin/marketplace", get(marketplace::page).post(marketplace::add))
        .route("/admin/marketplace/{id}/refresh", post(marketplace::refresh))
        .route("/admin/marketplace/{id}/remove", post(marketplace::remove))
        .route("/admin/marketplace/{id}/install", post(marketplace::install))
        .route("/admin/plugins/{editor}/{name}", get(plugins::detail))
        .route("/admin/plugins/{editor}/{name}/enable", post(plugins::enable))
        .route("/admin/plugins/{editor}/{name}/grant", post(plugins::grant))
        .route("/admin/plugins/{editor}/{name}/config", post(plugins::config))
        .route("/admin/plugins/{editor}/{name}/secret", post(plugins::secret))
        .route("/admin/plugins/{editor}/{name}/uninstall", post(plugins::uninstall))
        .route("/plugins/{editor}/{name}/action", post(plugins::action))
        .route("/plugins/{editor}/{name}/hook/{*rest}", axum::routing::any(plugins::hook))
        // API para clientes externos
        .nest("/v1", v1::routes())
}

async fn health() -> String {
    format!("ok {}", env!("CARGO_PKG_VERSION"))
}
