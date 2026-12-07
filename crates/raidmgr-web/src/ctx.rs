//! Contexto de cada petición: usuario, permisos, "ver como", idioma y zona horaria.
//!
//! "Ver como" es de solo lectura **forzada aquí**: cualquier petición que no sea GET/HEAD
//! con un "ver como" activo se rechaza al extraer el contexto, salvo salir del modo o cerrar sesión.

use axum::extract::FromRequestParts;
use axum::http::Method;
use axum::http::request::Parts;
use jiff::tz::TimeZone;
use raidmgr_db::guild::GuildSettings;
use raidmgr_db::users::User;
use raidmgr_db::{Actor, principal, sessions, users};
use raidmgr_domain::DomainError;
use raidmgr_domain::permissions::{Action, Principal};

use crate::AppState;
use crate::error::{AppError, AppResult};
use crate::i18n::Tr;
use crate::page::Page;
use crate::util::cookie;

pub const SESSION_COOKIE: &str = "rm_session";

/// Rutas de escritura permitidas en "ver como".
const VIEW_AS_ALLOWED: [&str; 2] = ["/view-as/exit", "/logout"];

#[derive(Debug, Clone)]
pub struct Ctx {
    /// Usuario real de la sesión.
    pub user: User,
    pub is_developer: bool,
    /// Permisos reales.
    pub real: Principal,
    /// Usuario observado en "ver como".
    pub view_as: Option<User>,
    /// Permisos efectivos (los del observado en "ver como").
    pub p: Principal,
    pub tr: Tr,
    pub guild: Option<GuildSettings>,
    pub tz: TimeZone,
    pub request_id: Option<String>,
    pub unread: i64,
    pub token: String,
}

impl Ctx {
    pub fn can(&self, a: Action) -> bool {
        self.p.can(a)
    }

    pub fn require(&self, a: Action) -> AppResult<()> {
        if self.can(a) {
            Ok(())
        } else {
            Err(DomainError::Forbidden.into())
        }
    }

    /// Actor de auditoría (siempre el usuario real).
    pub fn actor(&self) -> Actor {
        Actor::user(self.user.id, self.is_developer, self.request_id.clone())
    }

    /// Usuario cuyos datos se muestran (el observado en "ver como").
    pub fn viewer_id(&self) -> i64 {
        self.view_as.as_ref().map_or(self.user.id, |u| u.id)
    }

    pub fn guild(&self) -> AppResult<&GuildSettings> {
        self.guild.as_ref().ok_or(AppError::Setup)
    }

    /// Datos comunes de la plantilla base.
    pub fn page(&self, title_key: &str) -> Page {
        Page::new(self, title_key)
    }
}

impl FromRequestParts<AppState> for Ctx {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let token = cookie(&parts.headers, SESSION_COOKIE).ok_or(AppError::Login)?;
        let now = raidmgr_db::now_ms();
        let session = sessions::get(&st.db.read, &token, now)
            .await?
            .ok_or(AppError::Login)?;
        let user = users::get(&st.db.read, session.user_id)
            .await?
            .ok_or(AppError::Login)?;
        let is_dev = st.cfg.is_developer(&user);
        let real = principal::load(&st.db.read, user.id, is_dev).await?;

        let view_as = match session.view_as_user_id {
            Some(id) => users::get(&st.db.read, id).await?,
            None => None,
        };
        if view_as.is_some()
            && !matches!(parts.method, Method::GET | Method::HEAD)
            && !VIEW_AS_ALLOWED.contains(&parts.uri.path())
        {
            return Err(DomainError::ReadOnlyViewAs.into());
        }
        let p = match &view_as {
            Some(target) => {
                principal::load(&st.db.read, target.id, st.cfg.is_developer(target)).await?
            }
            None => real.clone(),
        };
        let guild = raidmgr_db::guild::settings(&st.db.read).await?;
        let lang = user
            .locale
            .clone()
            .or_else(|| guild.as_ref().map(|g| g.default_locale.clone()))
            .unwrap_or_else(|| st.cfg.fallback_locale.clone());
        let tz = guild
            .as_ref()
            .and_then(|g| raidmgr_domain::schedule::timezone(&g.timezone).ok())
            .unwrap_or(TimeZone::UTC);
        let request_id = parts
            .headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let unread = raidmgr_db::notifications::unread_count(
            &st.db.read,
            view_as.as_ref().map_or(user.id, |u| u.id),
        )
        .await?;
        Ok(Self {
            user,
            is_developer: is_dev,
            real,
            view_as,
            p,
            tr: Tr::new(&lang),
            guild,
            tz,
            request_id,
            unread,
            token,
        })
    }
}
