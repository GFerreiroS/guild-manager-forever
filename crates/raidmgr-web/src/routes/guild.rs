//! Pestaña Guild: todos los pjs que siguen en la guild, agrupados por rango, con filtro de clase
//! y búsqueda por nombre. La ve cualquier usuario con sesión (como la ficha de un pj).
//! En la cabecera, a la derecha del título, los botones de plugins del hueco `guild-actions`
//! (p. ej. "Sincronizar ahora" de Battle.net, D-97), filtrados por los permisos de cada plugin
//! (D-94). Solo el botón: nada de cifras ni explicaciones (D-96).

use std::collections::BTreeMap;

use askama::Template;
use axum::extract::{Query, State};
use axum::response::Html;
use raidmgr_db::characters::{self, Character};
use raidmgr_db::guild;
use raidmgr_domain::permissions::Action;
use raidmgr_plugin_host::{PanelView, Slot};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;

#[derive(Deserialize)]
pub struct GuildQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    class: String,
}

pub struct RankGroup {
    pub name: String,
    pub chars: Vec<Character>,
}

#[derive(Template)]
#[template(path = "guild.html")]
struct GuildPage {
    p: Page,
    guild_name: String,
    groups: Vec<RankGroup>,
    /// `(clase, pjs, elegida)` de toda la guild, para los filtros.
    classes: Vec<(i64, usize, bool)>,
    total: usize,
    claimed: usize,
    shown: usize,
    class: Option<i64>,
    q: String,
    /// Paneles del hueco `guild-actions`: de ellos solo se pintan los botones.
    actions: Vec<PanelView>,
    back: &'static str,
}

/// ¿Coincide el pj con la búsqueda? Por nombre, apellido o "nombre apellido", sin mayúsculas.
fn matches(c: &Character, q: &str) -> bool {
    q.is_empty() || c.display().to_lowercase().contains(q)
}

pub async fn list(
    State(st): State<AppState>,
    ctx: Ctx,
    Query(gq): Query<GuildQuery>,
) -> AppResult<Html<String>> {
    ctx.require(Action::ViewGuild)?;
    let guild_name = ctx.guild()?.guild_name.clone();
    let all = characters::in_guild(&st.db.read).await?;
    let mut by_class: BTreeMap<i64, usize> = BTreeMap::new();
    for c in &all {
        if let Some(id) = c.class_id {
            *by_class.entry(id).or_default() += 1;
        }
    }
    let total = all.len();
    let claimed = all.iter().filter(|c| c.is_claimed()).count();
    let class = gq.class.parse::<i64>().ok();
    let q = gq.q.trim().to_lowercase();
    let rank_names: BTreeMap<i64, String> = guild::ranks(&st.db.read)
        .await?
        .into_iter()
        .map(|r| (r.rank_index, r.name))
        .collect();

    // `in_guild` ya viene ordenado por rango: se agrupa en orden.
    let mut groups: Vec<(Option<i64>, RankGroup)> = Vec::new();
    let mut shown = 0;
    for c in all
        .into_iter()
        .filter(|c| class.is_none_or(|k| c.class_id == Some(k)) && matches(c, &q))
    {
        shown += 1;
        let rank = c.guild_rank_index;
        if groups.last().is_none_or(|(r, _)| *r != rank) {
            let name = match rank {
                Some(i) => rank_names
                    .get(&i)
                    .cloned()
                    .unwrap_or_else(|| ctx.tr.t1("guild-rank-n", "n", &i)),
                None => ctx.tr.t("guild-no-rank"),
            };
            groups.push((
                rank,
                RankGroup {
                    name,
                    chars: Vec::new(),
                },
            ));
        }
        if let Some((_, g)) = groups.last_mut() {
            g.chars.push(c);
        }
    }

    let page = GuildPage {
        p: ctx.page("guild-title").nav("guild"),
        guild_name,
        groups: groups.into_iter().map(|(_, g)| g).collect(),
        classes: by_class
            .into_iter()
            .map(|(id, n)| (id, n, class == Some(id)))
            .collect(),
        total,
        claimed,
        shown,
        class,
        q: gq.q,
        actions: st
            .host
            .panels_for(
                Slot::GuildActions,
                1,
                Some(ctx.viewer_id()),
                ctx.tr.lang,
                &|id| ctx.p.can_plugin(id, false),
            )
            .await,
        back: "/guild",
    };
    Ok(Html(page.render()?))
}
