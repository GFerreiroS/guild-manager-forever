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
    pub show_proposals: bool,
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
        let show_admin = p.can(Action::GuildSettings)
            || p.can(Action::ApproveClaims)
            || p.can(Action::ViewAuditAll)
            || p.can(Action::ViewAs);
        let show_proposals = p.can(Action::DecideGlobalProposal) || p.staffs_any();
        Self {
            tr: ctx.tr.clone(),
            title: ctx.tr.t(title_key),
            user_name: ctx.user.display(),
            view_as_name: ctx.view_as.as_ref().map(raidmgr_db::users::User::display),
            is_developer: ctx.is_developer,
            show_admin,
            show_proposals,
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
