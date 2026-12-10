//! Tiempo real (D-13): un único stream SSE por pestaña.
//!
//! El navegador dice qué página está viendo (`/live?path=/rosters/3`) y el servidor decide qué
//! cambios le interesan. El stream solo dice "esto cambió" (el nombre del tema), nunca datos: la
//! página se vuelve a pedir con la sesión del usuario, así que los permisos y el "ver como" se
//! siguen comprobando como en cualquier otra petición.

use std::convert::Infallible;

use axum::extract::{Query, State};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::Stream;
use raidmgr_db::{Area, Change};
use serde::Deserialize;
use tokio_stream::StreamExt as _;
use tokio_stream::wrappers::BroadcastStream;

use crate::AppState;
use crate::ctx::Ctx;

/// Qué cambios refrescan una página.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Topic {
    Event(i64),
    AnyEvent,
    Roster(i64),
    AnyRoster,
    User(i64),
    Area(Area),
}

impl Topic {
    pub fn matches(&self, c: Change) -> bool {
        match (self, c) {
            (Self::Event(a), Change::Event(b))
            | (Self::Roster(a), Change::Roster(b))
            | (Self::User(a), Change::User(b)) => *a == b,
            (Self::AnyEvent, Change::Event(_)) | (Self::AnyRoster, Change::Roster(_)) => true,
            (Self::Area(a), Change::Area(b)) => *a == b,
            _ => false,
        }
    }
}

/// Temas de una página, por su ruta. `users` son los usuarios cuyos avisos y perfil se muestran
/// (el de la sesión y, en "ver como", el observado). Una ruta desconocida solo vigila a esos.
pub fn topics_for(path: &str, users: &[i64]) -> Vec<Topic> {
    use Area::{Audit, Characters, Guild, Instances, Plugins, Users};
    use Topic::{AnyEvent, AnyRoster};
    let a = Topic::Area;
    let segs: Vec<&str> = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let id = |s: &str| s.parse::<i64>().ok();
    let mut t = match segs.as_slice() {
        [] => vec![AnyEvent, AnyRoster, a(Characters), a(Guild)],
        ["calendar"] => vec![AnyEvent, AnyRoster],
        ["rosters"] => vec![AnyRoster],
        ["rosters", r, ..] => id(r).map_or_else(Vec::new, |r| {
            vec![
                Topic::Roster(r),
                AnyEvent,
                a(Characters),
                a(Plugins),
                a(Instances),
            ]
        }),
        ["events", e, ..] => id(e).map_or_else(Vec::new, |e| {
            vec![Topic::Event(e), a(Characters), a(Plugins), a(Instances)]
        }),
        ["characters"] => vec![a(Characters)],
        ["characters", ..] => vec![a(Characters), AnyRoster, a(Plugins), a(Instances)],
        ["profile", ..] => vec![a(Characters), a(Plugins)],
        ["admin"] => vec![a(Users), a(Characters), a(Plugins)],
        ["admin", "guild", ..] => vec![a(Guild), a(Characters), a(Plugins)],
        ["admin", "users" | "view-as" | "developers", ..] => vec![a(Users)],
        // La pestaña Guild lleva el botón de Battle.net: cambia al acabar una sincronización.
        ["guild"] => vec![a(Characters), a(Guild), a(Plugins)],
        ["admin", "characters", ..] => vec![a(Characters), a(Guild)],
        ["admin", "instances", ..] => vec![a(Instances)],
        ["admin", "audit", ..] => vec![a(Audit)],
        ["admin", "plugins", ..] => vec![a(Plugins)],
        // Avisos y rutas desconocidas: solo el usuario (abajo).
        _ => vec![],
    };
    t.extend(users.iter().map(|u| Topic::User(*u)));
    t
}

#[derive(Debug, Deserialize)]
pub struct LiveQuery {
    #[serde(default)]
    path: String,
}

/// SSE: un evento `change` (con el tema como dato) por cada cambio que afecta a la página, y
/// `change` con `*` si se han perdido avisos (la página se refresca por si acaso).
pub async fn stream(
    State(st): State<AppState>,
    ctx: Ctx,
    Query(q): Query<LiveQuery>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let mut users = vec![ctx.user.id];
    if let Some(v) = &ctx.view_as {
        users.push(v.id);
    }
    let topics = topics_for(&q.path, &users);
    let rx = st.db.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(move |c| match c {
        Ok(c) if topics.iter().any(|t| t.matches(c)) => {
            Some(Ok(SseEvent::default().event("change").data(c.topic())))
        }
        Ok(_) => None,
        Err(_) => Some(Ok(SseEvent::default().event("change").data("*"))),
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_watch_what_they_show() {
        let roster = topics_for("/rosters/3", &[9]);
        assert!(roster.iter().any(|t| t.matches(Change::Roster(3))));
        assert!(!roster.iter().any(|t| t.matches(Change::Roster(4))));
        assert!(roster.iter().any(|t| t.matches(Change::Event(77))));
        assert!(roster.iter().any(|t| t.matches(Change::User(9))));
        assert!(!roster.iter().any(|t| t.matches(Change::User(10))));

        let event = topics_for("/events/5?x=1", &[9]);
        assert!(event.iter().any(|t| t.matches(Change::Event(5))));
        assert!(!event.iter().any(|t| t.matches(Change::Event(6))));
        assert!(event.iter().any(|t| t.matches(Change::Area(Area::Plugins))));

        let users = topics_for("/admin/users", &[1]);
        assert!(users.iter().any(|t| t.matches(Change::Area(Area::Users))));
        assert!(!users.iter().any(|t| t.matches(Change::Area(Area::Audit))));

        assert!(
            topics_for("/admin/guild", &[])
                .iter()
                .any(|t| t.matches(Change::Area(Area::Characters)))
        );
    }

    #[test]
    fn unknown_or_bad_paths_only_watch_the_user() {
        for p in ["/nope", "/notifications", "/rosters/abc", "/events/x/live"] {
            let t = topics_for(p, &[2]);
            assert!(t.iter().all(|t| matches!(t, Topic::User(2))), "{p}: {t:?}");
        }
    }
}
