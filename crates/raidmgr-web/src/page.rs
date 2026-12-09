//! Datos comunes de todas las páginas y ayudas de formato para las plantillas.

use jiff::tz::TimeZone;
use raidmgr_domain::permissions::Action;

use crate::ctx::Ctx;
use crate::i18n::Tr;

#[derive(Debug, Clone)]
pub struct Page {
    pub tr: Tr,
    pub title: String,
    pub user_name: String,
    pub view_as_name: Option<String>,
    pub is_developer: bool,
    pub show_admin: bool,
    /// Pestaña Guild (permiso de ver del área Guild).
    pub show_guild: bool,
    /// Plugins cuyos botones no puede pulsar (D-94).
    pub plugins_locked: Vec<String>,
    pub unread: i64,
    pub asset_v: &'static str,
    pub tz: TimeZone,
    pub tz_name: String,
    /// Sección activa de la navegación.
    pub nav: &'static str,
}

impl Page {
    pub fn new(ctx: &Ctx, title_key: &str) -> Self {
        let p = &ctx.p;
        let show_admin = [
            Action::GuildSettings,
            Action::ApproveUsers,
            Action::ApproveClaims,
            Action::ManageCharacters,
            Action::RecordLockouts,
            Action::ViewAuditAll,
            Action::ViewAs,
        ]
        .into_iter()
        .any(|a| p.can(a));
        Self {
            tr: ctx.tr.clone(),
            title: ctx.tr.t(title_key),
            user_name: ctx.user.display(),
            view_as_name: ctx.view_as.as_ref().map(raidmgr_db::users::User::display),
            is_developer: ctx.is_developer,
            show_admin,
            show_guild: p.can(Action::ViewGuild),
            plugins_locked: p
                .plugins
                .keys()
                .filter(|id| !p.can_plugin(id, true))
                .cloned()
                .collect(),
            unread: ctx.unread,
            asset_v: crate::assets::VERSION.as_str(),
            tz: ctx.tz.clone(),
            tz_name: ctx
                .guild
                .as_ref()
                .map_or_else(|| "UTC".to_owned(), |g| g.timezone.clone()),
            nav: "",
        }
    }

    /// ¿Se esconden los botones de este plugin?
    pub fn plugin_locked(&self, plugin_id: &str) -> bool {
        self.plugins_locked.iter().any(|id| id == plugin_id)
    }

    #[must_use]
    pub fn nav(mut self, nav: &'static str) -> Self {
        self.nav = nav;
        self
    }

    #[must_use]
    pub fn title_raw(mut self, title: String) -> Self {
        self.title = title;
        self
    }

    pub fn t(&self, key: &str) -> String {
        self.tr.t(key)
    }

    pub fn t1(&self, key: &str, name: &str, value: impl std::fmt::Display) -> String {
        self.tr.t1(key, name, &value)
    }

    /// `a == Some(b)` sin pelearse con las referencias que genera Askama.
    pub fn is(&self, a: &Option<i64>, b: &i64) -> bool {
        *a == Some(*b)
    }

    /// `a == Some(b)` para textos opcionales.
    pub fn is_str(&self, a: &Option<String>, b: &str) -> bool {
        a.as_deref() == Some(b)
    }

    pub fn read_only(&self) -> bool {
        self.view_as_name.is_some()
    }

    fn local(&self, ms: i64) -> Option<jiff::civil::DateTime> {
        raidmgr_domain::schedule::local_datetime(ms, &self.tz).ok()
    }

    /// "mié 9 dic · 22:00" en la zona de la guild.
    pub fn dt(&self, ms: &i64) -> String {
        let Some(d) = self.local(*ms) else {
            return String::new();
        };
        format!(
            "{} {} {} · {:02}:{:02}",
            self.tr
                .t(&format!("wd-{}", d.date().weekday().to_monday_one_offset())),
            d.day(),
            self.tr.t(&format!("mo-{}", d.month())),
            d.hour(),
            d.minute()
        )
    }

    /// "mié 9 dic".
    pub fn date(&self, ms: &i64) -> String {
        let Some(d) = self.local(*ms) else {
            return String::new();
        };
        format!(
            "{} {} {}",
            self.tr
                .t(&format!("wd-{}", d.date().weekday().to_monday_one_offset())),
            d.day(),
            self.tr.t(&format!("mo-{}", d.month()))
        )
    }

    /// "22:00".
    pub fn time(&self, ms: &i64) -> String {
        self.local(*ms)
            .map_or_default(|d| format!("{:02}:{:02}", d.hour(), d.minute()))
    }

    /// Día del mes ("9").
    pub fn day_num(&self, ms: &i64) -> String {
        self.local(*ms).map_or_default(|d| d.day().to_string())
    }

    /// Mes abreviado ("dic").
    pub fn month_short(&self, ms: &i64) -> String {
        self.local(*ms)
            .map_or_default(|d| self.tr.t(&format!("mo-{}", d.month())))
    }

    /// Cuánto falta, en corto ("en 3 h", "en 2 d"); vacío si ya pasó.
    pub fn until(&self, ms: &i64) -> String {
        let now = jiff::Timestamp::now().as_millisecond();
        let mins = (*ms - now) / 60_000;
        if mins < 0 {
            String::new()
        } else if mins < 60 {
            self.t1("rel-minutes", "n", mins)
        } else if mins < 48 * 60 {
            self.t1("rel-hours", "n", mins / 60)
        } else {
            self.t1("rel-days", "n", mins / (24 * 60))
        }
    }

    /// Valor para `<input type="datetime-local">`.
    pub fn input_dt(&self, ms: &i64) -> String {
        self.local(*ms).map_or_default(|d| {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}",
                d.year(),
                d.month(),
                d.day(),
                d.hour(),
                d.minute()
            )
        })
    }

    /// Fecha y hora completas (auditoría).
    pub fn full(&self, ms: &i64) -> String {
        self.local(*ms).map_or_default(|d| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                d.year(),
                d.month(),
                d.day(),
                d.hour(),
                d.minute(),
                d.second()
            )
        })
    }

    /// Clase CSS del color de clase de `WoW`.
    pub fn class_css(&self, class_id: &Option<i64>) -> String {
        class_id.map_or_else(|| "c-0".to_owned(), |c| format!("c-{c}"))
    }

    /// Nombre de la clase de `WoW`.
    pub fn class_name(&self, class_id: &Option<i64>) -> String {
        class_id.map_or_default(|c| self.tr.t(&format!("class-{c}")))
    }

    /// Icono del sprite (`assets/icons.svg`). Decorativo: el texto o el `aria-label` del control
    /// dicen lo que es. `name` siempre es un literal de la plantilla.
    pub fn icon(&self, name: &str) -> String {
        format!(
            r#"<svg class="i" aria-hidden="true" focusable="false"><use href="/assets/icons.svg?v={}#{name}"></use></svg>"#,
            self.asset_v
        )
    }

    /// Cara del pj con el anillo del color de su clase (`size`: `xs`, `sm`, `md`, `lg`).
    pub fn avatar(&self, id: &i64, class_id: &Option<i64>, size: &str) -> String {
        format!(
            r#"<img class="av av-{size} {}" src="/characters/{id}/portrait/avatar" alt="" loading="lazy" decoding="async">"#,
            self.class_css(class_id)
        )
    }

    /// Icono de un rol de raid (`tank`, `heal`, `dps`), con su color.
    pub fn role_icon(&self, role: &str) -> String {
        let name = match role {
            "tank" => "tank",
            "heal" => "heal",
            _ => "dps",
        };
        format!(r#"<span class="ri ri-{name}">{}</span>"#, self.icon(name))
    }

    /// Icono de una respuesta (`yes`, `no`, `late`, `tentative`, `bench`).
    pub fn status_icon(&self, status: &str) -> String {
        let name = match status {
            "yes" => "check",
            "no" => "x",
            "late" => "clock",
            "tentative" => "question",
            _ => "bench",
        };
        self.icon(name)
    }

    /// Icono de una asistencia (`present`, `late`, `no_show`, `excused`).
    pub fn attendance_icon(&self, value: &str) -> String {
        let name = match value {
            "present" => "check",
            "late" => "clock",
            "no_show" => "x",
            _ => "doc",
        };
        self.icon(name)
    }

    /// Tono de un porcentaje de asistencia: `good` (≥ 80), `mid` (≥ 50) o `bad`.
    pub fn rate_tone(&self, rate: &i64) -> &'static str {
        match *rate {
            80.. => "good",
            50..=79 => "mid",
            _ => "bad",
        }
    }

    /// Clase de color de una asistencia.
    pub fn attendance_tone(&self, value: &str) -> &'static str {
        match value {
            "present" => "st-yes",
            "no_show" => "st-no",
            "late" => "st-late",
            _ => "st-bench",
        }
    }

    /// Inicial del usuario para su insignia.
    pub fn user_initial(&self) -> String {
        self.user_name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_default(|c| c.to_uppercase().collect())
    }

    /// Texto de un valor de enumeración (`prefijo-valor`).
    pub fn label(&self, prefix: &str, value: &str) -> String {
        self.tr.t(&format!("{prefix}-{}", value.replace('_', "-")))
    }

    pub fn opt_label(&self, prefix: &str, value: &Option<String>) -> String {
        value.as_deref().map_or_default(|v| self.label(prefix, v))
    }
}

/// Convierte el valor de un `<input type="datetime-local">` (hora de la guild) a UTC.
pub fn parse_input_dt(value: &str, tz: &TimeZone) -> Result<i64, raidmgr_domain::DomainError> {
    let (d, t) = value
        .split_once('T')
        .ok_or(raidmgr_domain::DomainError::InvalidDateTime)?;
    let date = raidmgr_domain::schedule::parse_date(d)?;
    let time = raidmgr_domain::schedule::parse_local_time(&t[..t.len().min(5)])?;
    raidmgr_domain::schedule::local_to_utc(date, time, tz)
}
