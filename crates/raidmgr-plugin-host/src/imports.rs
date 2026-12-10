//! Funciones que el core ofrece a los plugins (imports del WIT). Cada una comprueba la concesión
//! antes de actuar; nunca se fía de lo que el plugin diga de sí mismo.

use std::sync::Arc;

use raidmgr_db::{
    Actor, DbError, characters, events, guild, instances, lineup, now_ms, outbox, plugins, rosters,
    signups, users,
};
use raidmgr_domain::{DomainError, GrantMode};
use serde_json::Value;

use crate::runtime::raidmgr::plugin::{
    config, domain_read, domain_write, events as wevents, identity, kv, logging, outbound_http,
    plugin_data, plugins as wplugins, secrets,
};
use crate::runtime::{Shared, State, wit, wui};
use crate::write::{WriteOp, WriteOutcome, submit};

type R<T> = Result<T, wit::PluginError>;

const MAX_DATA_BYTES: usize = 64 * 1024;
const MAX_KV_BYTES: usize = 1 << 20;

fn map_db(e: DbError) -> wit::PluginError {
    match e {
        DbError::Domain(DomainError::NotFound) => wit::PluginError::NotFound,
        DbError::Domain(DomainError::Forbidden) => {
            wit::PluginError::PermissionDenied("forbidden".into())
        }
        DbError::Domain(d) => wit::PluginError::Invalid(d.fluent_key().to_owned()),
        other => {
            tracing::warn!(error = %other, "error de base de datos en una llamada de plugin");
            wit::PluginError::Internal("db".into())
        }
    }
}

fn u32o(v: Option<i64>) -> Option<u32> {
    v.and_then(|v| u32::try_from(v).ok())
}

fn u32v(v: i64) -> u32 {
    u32::try_from(v).unwrap_or_default()
}

fn kind_str(k: wit::EntityKind) -> &'static str {
    match k {
        wit::EntityKind::Guild => "guild",
        wit::EntityKind::Character => "character",
        wit::EntityKind::Roster => "roster",
        wit::EntityKind::Event => "event",
    }
}

fn parse_role(s: &str) -> wit::Role {
    match s {
        "tank" => wit::Role::Tank,
        "heal" => wit::Role::Heal,
        _ => wit::Role::Dps,
    }
}

fn role_str(r: wit::Role) -> &'static str {
    match r {
        wit::Role::Tank => "tank",
        wit::Role::Heal => "heal",
        wit::Role::Dps => "dps",
    }
}

impl State {
    fn shared(&self) -> R<Arc<Shared>> {
        self.shared
            .upgrade()
            .ok_or_else(|| wit::PluginError::Internal("host parado".into()))
    }

    fn block<T>(&self, f: impl Future<Output = Result<T, DbError>>) -> R<T> {
        let sh = self.shared()?;
        sh.rt.block_on(f).map_err(map_db)
    }

    /// Lectura: el manifiesto la pide y la concesión no es `deny`.
    fn can_read(&self, cap: &str) -> R<()> {
        if !self.manifest.reads(cap) {
            return Err(wit::PluginError::PermissionDenied(format!("read:{cap}")));
        }
        let sh = self.shared()?;
        let id = self.id.clone();
        let mode = sh
            .rt
            .block_on(plugins::effective_mode(
                &sh.db.read,
                &id,
                &format!("read:{cap}"),
                None,
            ))
            .map_err(map_db)?;
        match mode {
            Some(GrantMode::Direct) => Ok(()),
            _ => Err(wit::PluginError::PermissionDenied(format!("read:{cap}"))),
        }
    }

    fn write(&self, op: &WriteOp) -> R<wit::WriteOutcome> {
        if !self
            .manifest
            .permissions
            .write
            .iter()
            .any(|c| c == op.capability())
        {
            return Ok(wit::WriteOutcome::Denied(format!(
                "write:{}",
                op.capability()
            )));
        }
        let sh = self.shared()?;
        let id = self.id.clone();
        let outcome = sh
            .rt
            .block_on(async {
                let actor = Actor::plugin(&id);
                let mut tx = sh.db.begin(&actor).await?;
                let out = submit(&mut tx, &sh.db.read, &id, op).await?;
                tx.commit(&sh.db).await?;
                Ok::<_, DbError>(out)
            })
            .map_err(map_db)?;
        Ok(match outcome {
            WriteOutcome::Applied => wit::WriteOutcome::Applied,
            WriteOutcome::Denied(c) => wit::WriteOutcome::Denied(c),
        })
    }
}

impl wit::Host for State {}
impl wui::Host for State {}

fn character(c: characters::Character) -> wit::Character {
    let claimed = c.is_claimed();
    wit::Character {
        id: c.id,
        region: c.region,
        name: c.name,
        surname: c.surname,
        blizzard_id: c.blizzard_id,
        class_id: u32o(c.class_id),
        level: u32o(c.level),
        claimed,
        in_guild: c.in_guild,
        guild_rank_index: c.guild_rank_index.and_then(|r| u8::try_from(r).ok()),
    }
}

fn raid_event(e: events::Event) -> wit::RaidEvent {
    wit::RaidEvent {
        id: e.id,
        roster_id: e.roster_id,
        instance_id: e.instance_id,
        title: e.title,
        starts_at_ms: e.starts_at,
        duration_min: u32v(e.duration_min),
        status: match e.status.as_str() {
            "cancelled" => wit::EventStatus::Cancelled,
            "done" => wit::EventStatus::Done,
            _ => wit::EventStatus::Scheduled,
        },
        lineup_published: e.lineup_published_at.is_some(),
    }
}

fn lockout_source(s: &str) -> wit::LockoutSource {
    match s {
        "wcl" => wit::LockoutSource::Wcl,
        "addon" => wit::LockoutSource::Addon,
        "blizzard" => wit::LockoutSource::Blizzard,
        _ => wit::LockoutSource::Manual,
    }
}

impl domain_read::Host for State {
    fn get_guild(&mut self) -> R<wit::GuildInfo> {
        self.can_read("guild")?;
        let sh = self.shared()?;
        let g = self
            .block(guild::settings(&sh.db.read))?
            .ok_or(wit::PluginError::NotFound)?;
        Ok(wit::GuildInfo {
            region: g.region,
            slug: g.guild_slug,
            name: g.guild_name,
            ruleset_id: u32o(g.ruleset_id),
            timezone: g.timezone,
            default_locale: g.default_locale,
        })
    }

    fn get_character(&mut self, id: i64) -> R<wit::Character> {
        self.can_read("characters")?;
        let sh = self.shared()?;
        self.block(characters::get(&sh.db.read, id))?
            .map(character)
            .ok_or(wit::PluginError::NotFound)
    }

    fn find_character(
        &mut self,
        region: String,
        name: String,
        surname: String,
    ) -> R<Option<wit::Character>> {
        self.can_read("characters")?;
        let sh = self.shared()?;
        Ok(self
            .block(characters::find(&sh.db.read, &region, &name, &surname))?
            .map(character))
    }

    fn find_character_by_blizzard_id(&mut self, blizzard_id: i64) -> R<Option<wit::Character>> {
        self.can_read("characters")?;
        let sh = self.shared()?;
        Ok(self
            .block(characters::by_blizzard_id(&sh.db.read, blizzard_id))?
            .map(character))
    }

    fn list_characters(&mut self, after_id: Option<i64>, limit: u32) -> R<Vec<wit::Character>> {
        self.can_read("characters")?;
        let sh = self.shared()?;
        let limit = i64::from(limit.clamp(1, 500));
        Ok(self
            .block(characters::list(&sh.db.read, after_id.unwrap_or(0), limit))?
            .into_iter()
            .map(character)
            .collect())
    }

    fn list_rosters(&mut self) -> R<Vec<wit::Roster>> {
        self.can_read("rosters")?;
        let sh = self.shared()?;
        let list = self.block(rosters::list(&sh.db.read, true, now_ms()))?;
        let mut out = Vec::new();
        for s in list {
            if let Some(r) = self.block(rosters::get(&sh.db.read, s.id))? {
                out.push(roster(r));
            }
        }
        Ok(out)
    }

    fn get_roster(&mut self, id: i64) -> R<wit::Roster> {
        self.can_read("rosters")?;
        let sh = self.shared()?;
        self.block(rosters::get(&sh.db.read, id))?
            .map(roster)
            .ok_or(wit::PluginError::NotFound)
    }

    fn list_roster_members(&mut self, roster_id: i64) -> R<Vec<wit::RosterMember>> {
        self.can_read("rosters")?;
        let sh = self.shared()?;
        Ok(self
            .block(rosters::members(&sh.db.read, roster_id))?
            .into_iter()
            .map(|m| wit::RosterMember {
                roster_id,
                character_id: m.character_id,
                mgmt_role: match m.mgmt_role.as_str() {
                    "leader" => wit::MgmtRole::Leader,
                    "officer" => wit::MgmtRole::Officer,
                    _ => wit::MgmtRole::Member,
                },
                can_tank: m.can_tank,
                can_heal: m.can_heal,
                can_dps: m.can_dps,
            })
            .collect())
    }

    fn list_instances(&mut self) -> R<Vec<wit::Instance>> {
        self.can_read("instances")?;
        let sh = self.shared()?;
        Ok(self
            .block(instances::list(&sh.db.read))?
            .into_iter()
            .map(|i| wit::Instance {
                id: i.id,
                name: i.name,
                size: u32v(i.size),
                reset_period_days: u32v(i.reset_period_days),
                reset_anchor_ms: i.reset_anchor_at,
                lockout_group: i.lockout_group,
            })
            .collect())
    }

    fn list_bosses(&mut self, instance_id: i64) -> R<Vec<wit::Boss>> {
        self.can_read("instances")?;
        let sh = self.shared()?;
        Ok(self
            .block(instances::bosses(&sh.db.read, instance_id))?
            .into_iter()
            .map(|b| wit::Boss {
                id: b.id,
                instance_id: b.instance_id,
                name: b.name,
                ordinal: u32v(b.ordinal),
            })
            .collect())
    }

    fn get_event(&mut self, id: i64) -> R<wit::RaidEvent> {
        self.can_read("events")?;
        let sh = self.shared()?;
        self.block(events::get(&sh.db.read, id))?
            .map(raid_event)
            .ok_or(wit::PluginError::NotFound)
    }

    fn list_events(&mut self, from_ms: i64, to_ms: i64) -> R<Vec<wit::RaidEvent>> {
        self.can_read("events")?;
        if to_ms < from_ms || to_ms - from_ms > 93 * 86_400_000 {
            return Err(wit::PluginError::Invalid("range".into()));
        }
        let sh = self.shared()?;
        Ok(self
            .block(events::between(&sh.db.read, from_ms, to_ms, None))?
            .into_iter()
            .map(raid_event)
            .collect())
    }

    fn list_signups(&mut self, event_id: i64) -> R<Vec<wit::Signup>> {
        self.can_read("signups")?;
        let sh = self.shared()?;
        Ok(self
            .block(signups::for_event(&sh.db.read, event_id))?
            .into_iter()
            .map(|s| wit::Signup {
                event_id: s.event_id,
                character_id: s.character_id,
                kind: if s.kind == "volunteer" {
                    wit::SignupKind::Volunteer
                } else {
                    wit::SignupKind::Member
                },
                status: match s.status.as_str() {
                    "yes" => wit::SignupStatus::Yes,
                    "late" => wit::SignupStatus::Late,
                    "tentative" => wit::SignupStatus::Tentative,
                    "bench" => wit::SignupStatus::Bench,
                    _ => wit::SignupStatus::No,
                },
                role: s.role.as_deref().map(parse_role),
                comment: s.comment,
            })
            .collect())
    }

    fn list_lineup(&mut self, event_id: i64) -> R<Vec<wit::LineupSlot>> {
        self.can_read("lineup")?;
        let sh = self.shared()?;
        Ok(self
            .block(lineup::for_event(&sh.db.read, event_id))?
            .into_iter()
            .map(|s| wit::LineupSlot {
                event_id: s.event_id,
                character_id: s.character_id,
                role: parse_role(&s.role),
                source: if s.source == "loan" {
                    wit::LineupSource::Loan
                } else {
                    wit::LineupSource::Member
                },
                attendance: s.attendance.as_deref().map(|a| match a {
                    "present" => wit::Attendance::Present,
                    "late" => wit::Attendance::Late,
                    "excused" => wit::Attendance::Excused,
                    _ => wit::Attendance::NoShow,
                }),
            })
            .collect())
    }

    fn list_current_lockouts(
        &mut self,
        character_id: i64,
        instance_id: i64,
    ) -> R<Vec<wit::LockoutKill>> {
        self.can_read("lockouts")?;
        let sh = self.shared()?;
        Ok(self
            .block(instances::current_lockouts(
                &sh.db.read,
                character_id,
                instance_id,
                now_ms(),
            ))?
            .into_iter()
            .map(|k| wit::LockoutKill {
                character_id: k.character_id,
                boss_id: k.boss_id,
                killed_at_ms: k.killed_at,
                source: lockout_source(&k.source),
            })
            .collect())
    }
}

fn roster(r: rosters::Roster) -> wit::Roster {
    wit::Roster {
        id: r.id,
        name: r.name,
        size: u32v(r.size),
        min_tanks: u32v(r.min_tanks),
        min_heals: u32v(r.min_heals),
        archived: r.archived_at.is_some(),
    }
}

impl domain_write::Host for State {
    fn sync_guild_member(&mut self, m: domain_write::GuildMemberSync) -> R<wit::WriteOutcome> {
        self.write(&WriteOp::SyncGuildMember {
            region: m.region,
            name: m.name,
            surname: m.surname,
            blizzard_id: m.blizzard_id,
            class_id: m.class_id.map(i64::from),
            level: m.level.map(i64::from),
            rank_index: i64::from(m.rank_index),
        })
    }

    fn mark_left_guild(&mut self, character_id: i64) -> R<wit::WriteOutcome> {
        self.write(&WriteOp::MarkLeftGuild { character_id })
    }

    fn update_character_profile(
        &mut self,
        p: domain_write::CharacterProfile,
    ) -> R<wit::WriteOutcome> {
        self.write(&WriteOp::UpdateCharacterProfile {
            character_id: p.character_id,
            blizzard_id: p.blizzard_id,
            name: p.name,
            surname: p.surname,
            class_id: p.class_id.map(i64::from),
            level: p.level.map(i64::from),
        })
    }

    fn set_character_portrait(
        &mut self,
        character_id: i64,
        kind: wit::PortraitKind,
        image: Vec<u8>,
    ) -> R<wit::WriteOutcome> {
        let kind = match kind {
            wit::PortraitKind::Avatar => "avatar",
            wit::PortraitKind::Inset => "inset",
        };
        self.write(&WriteOp::SetCharacterPortrait {
            character_id,
            kind: kind.into(),
            image,
        })
    }

    fn record_lockout_kill(&mut self, k: wit::LockoutKill) -> R<wit::WriteOutcome> {
        let source = match k.source {
            wit::LockoutSource::Wcl => "wcl",
            wit::LockoutSource::Addon => "addon",
            wit::LockoutSource::Blizzard => "blizzard",
            wit::LockoutSource::Manual => "manual",
        };
        self.write(&WriteOp::RecordLockoutKill {
            character_id: k.character_id,
            boss_id: k.boss_id,
            killed_at_ms: k.killed_at_ms,
            source: source.into(),
        })
    }

    fn set_signup(&mut self, i: domain_write::SignupInput) -> R<wit::WriteOutcome> {
        let status = match i.status {
            wit::SignupStatus::Yes => "yes",
            wit::SignupStatus::No => "no",
            wit::SignupStatus::Late => "late",
            wit::SignupStatus::Tentative => "tentative",
            wit::SignupStatus::Bench => "bench",
        };
        self.write(&WriteOp::SetSignup {
            event_id: i.event_id,
            character_id: i.character_id,
            status: status.into(),
            role: i.role.map(|r| role_str(r).to_owned()),
            comment: i.comment,
            on_behalf_of_user: i.on_behalf_of_user,
        })
    }

    fn set_attendance(
        &mut self,
        event_id: i64,
        character_id: i64,
        value: wit::Attendance,
    ) -> R<wit::WriteOutcome> {
        let value = match value {
            wit::Attendance::Present => "present",
            wit::Attendance::Late => "late",
            wit::Attendance::NoShow => "no_show",
            wit::Attendance::Excused => "excused",
        };
        self.write(&WriteOp::SetAttendance {
            event_id,
            character_id,
            value: value.into(),
        })
    }

    fn notify_user(
        &mut self,
        user_id: i64,
        kind: String,
        params_json: String,
        link: Option<String>,
    ) -> R<wit::WriteOutcome> {
        // La clave Fluent del aviso queda en el espacio del plugin.
        let kind = format!("plugin-{}-{kind}", self.id.replace('/', "-"));
        self.write(&WriteOp::NotifyUser {
            user_id,
            kind,
            params_json,
            link,
        })
    }
}

impl plugin_data::Host for State {
    fn get(
        &mut self,
        plugin: Option<String>,
        kind: wit::EntityKind,
        id: i64,
        key: String,
    ) -> R<Option<String>> {
        let sh = self.shared()?;
        let owner = plugin.unwrap_or_else(|| self.id.clone());
        self.block(plugins::data_get(
            &sh.db.read,
            &owner,
            &self.id,
            kind_str(kind),
            id,
            &key,
        ))
    }

    fn put(
        &mut self,
        kind: wit::EntityKind,
        id: i64,
        key: String,
        data_json: String,
        private: bool,
    ) -> R<()> {
        if data_json.len() > MAX_DATA_BYTES || key.is_empty() || key.len() > 64 {
            return Err(wit::PluginError::Invalid("size".into()));
        }
        serde_json::from_str::<Value>(&data_json)
            .map_err(|_| wit::PluginError::Invalid("json".into()))?;
        let private = private || self.manifest.is_private(kind_str(kind), &key);
        let sh = self.shared()?;
        self.wrote = true;
        self.block(plugins::data_put(
            sh.db.write_pool(),
            &self.id,
            kind_str(kind),
            id,
            &key,
            &data_json,
            private,
            now_ms(),
        ))
    }

    fn delete(&mut self, kind: wit::EntityKind, id: i64, key: String) -> R<()> {
        let sh = self.shared()?;
        self.wrote = true;
        self.block(plugins::data_delete(
            sh.db.write_pool(),
            &self.id,
            kind_str(kind),
            id,
            &key,
        ))
    }

    fn list_keys(
        &mut self,
        plugin: Option<String>,
        kind: wit::EntityKind,
        id: i64,
    ) -> R<Vec<String>> {
        let sh = self.shared()?;
        let owner = plugin.unwrap_or_else(|| self.id.clone());
        self.block(plugins::data_keys(
            &sh.db.read,
            &owner,
            &self.id,
            kind_str(kind),
            id,
        ))
    }
}

impl kv::Host for State {
    fn get(&mut self, key: String) -> R<Option<Vec<u8>>> {
        let sh = self.shared()?;
        self.block(plugins::kv_get(&sh.db.read, &self.id, &key))
    }

    fn set(&mut self, key: String, value: Vec<u8>) -> R<()> {
        if value.len() > MAX_KV_BYTES || key.is_empty() || key.len() > 128 {
            return Err(wit::PluginError::Invalid("size".into()));
        }
        let sh = self.shared()?;
        self.wrote = true;
        self.block(plugins::kv_set(
            sh.db.write_pool(),
            &self.id,
            &key,
            &value,
            now_ms(),
        ))
    }

    fn delete(&mut self, key: String) -> R<()> {
        let sh = self.shared()?;
        self.wrote = true;
        self.block(plugins::kv_delete(sh.db.write_pool(), &self.id, &key))
    }
}

impl secrets::Host for State {
    fn get(&mut self, name: String) -> R<Option<String>> {
        if !self.manifest.secrets.names.contains(&name) {
            return Err(wit::PluginError::PermissionDenied(format!("secret:{name}")));
        }
        let sh = self.shared()?;
        let Some((nonce, ct)) = self.block(plugins::secret(&sh.db.read, &self.id, &name))? else {
            return Ok(None);
        };
        let key = sh
            .secret_key
            .as_ref()
            .ok_or_else(|| wit::PluginError::Internal("sin clave de secretos".into()))?;
        key.open(&crate::secrets::aad(&self.id, &name), &nonce, &ct)
            .map(Some)
            .map_err(|_| wit::PluginError::Internal("secreto ilegible".into()))
    }
}

impl config::Host for State {
    fn get(&mut self, roster_id: Option<i64>) -> R<String> {
        let sh = self.shared()?;
        let (_, json) = self.block(async {
            Ok::<_, raidmgr_db::DbError>(
                crate::runtime::roster_config(&sh.db, &self.id, roster_id).await,
            )
        })?;
        Ok(json)
    }
}

impl outbound_http::Host for State {
    fn send(&mut self, req: wit::HttpRequest) -> R<wit::HttpResponse> {
        let url =
            reqwest::Url::parse(&req.url).map_err(|_| wit::PluginError::Invalid("url".into()))?;
        if url.scheme() != "https" {
            return Err(wit::PluginError::PermissionDenied("solo https".into()));
        }
        let host = url.host_str().unwrap_or_default().to_owned();
        if !self.manifest.allows_host(&host) {
            return Err(wit::PluginError::PermissionDenied(format!(
                "network:{host}"
            )));
        }
        let method = reqwest::Method::from_bytes(req.method.to_ascii_uppercase().as_bytes())
            .map_err(|_| wit::PluginError::Invalid("method".into()))?;
        let sh = self.shared()?;
        let max = sh.cfg.max_http_response_bytes;
        let id = self.id.clone();
        sh.rt.block_on(async {
            let mut b = sh.http.request(method, url);
            for h in req.headers {
                b = b.header(h.name, h.value);
            }
            let mut resp = b.body(req.body).send().await.map_err(|e| {
                if e.is_timeout() {
                    wit::PluginError::Timeout
                } else {
                    wit::PluginError::Internal(format!("http: {e}"))
                }
            })?;
            let status = resp.status().as_u16();
            let headers = resp
                .headers()
                .iter()
                .filter_map(|(k, v)| {
                    v.to_str().ok().map(|v| wit::HttpHeader {
                        name: k.as_str().to_owned(),
                        value: v.to_owned(),
                    })
                })
                .collect();
            let mut body = Vec::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| wit::PluginError::Internal(format!("http: {e}")))?
            {
                if body.len() + chunk.len() > max {
                    tracing::warn!(plugin = %id, "respuesta HTTP demasiado grande");
                    return Err(wit::PluginError::Invalid("response too large".into()));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(wit::HttpResponse {
                status,
                headers,
                body,
            })
        })
    }
}

impl wevents::Host for State {
    fn emit(&mut self, name: String, payload_json: String) -> R<()> {
        let ok = !name.is_empty()
            && name.len() <= 64
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
        if !ok {
            return Err(wit::PluginError::Invalid("name".into()));
        }
        let payload: Value = serde_json::from_str(&payload_json)
            .map_err(|_| wit::PluginError::Invalid("json".into()))?;
        let sh = self.shared()?;
        let kind = format!("plugin.{}.{name}", self.id);
        let id = self.id.clone();
        self.block(async {
            let actor = Actor::plugin(&id);
            let mut tx = sh.db.begin(&actor).await?;
            outbox::emit(&mut tx, &kind, &payload).await?;
            tx.commit(&sh.db).await
        })
    }
}

impl wplugins::Host for State {
    fn call(&mut self, plugin: String, function: String, args_json: String) -> R<String> {
        if plugin == self.id {
            return Err(wit::PluginError::Invalid("self-call".into()));
        }
        if !self.manifest.dependencies.contains_key(&plugin) {
            return Err(wit::PluginError::PermissionDenied(format!(
                "dependency:{plugin}"
            )));
        }
        if self.depth >= 3 {
            return Err(wit::PluginError::Invalid("call depth".into()));
        }
        let sh = self.shared()?;
        let target = sh.get(&plugin).ok_or(wit::PluginError::NotFound)?;
        if !target.manifest.exports.functions.contains(&function) {
            return Err(wit::PluginError::NotFound);
        }
        let caller = self.id.clone();
        tracing::info!(caller = %caller, plugin = %plugin, function = %function, "llamada entre plugins");
        sh.call(
            &plugin,
            sh.cfg.interactive_timeout,
            self.depth + 1,
            |store, b| {
                b.raidmgr_plugin_handler()
                    .call_call(store, &function, &args_json)
            },
        )
        .map_err(|e| match e {
            crate::CallError::Unavailable => wit::PluginError::NotFound,
            crate::CallError::Failed(m) => wit::PluginError::Internal(m),
            crate::CallError::Busy => wit::PluginError::Internal("plugin ocupado".into()),
        })
    }
}

impl identity::Host for State {
    fn complete_login(&mut self, state: String, account: identity::ExternalAccount) -> R<String> {
        // Crear o abrir cuentas exige la concesión en modo directo.
        self.identity_allowed()?;
        let sh = self.shared()?;
        let token = self.block(raidmgr_db::external_login::complete(
            sh.db.write_pool(),
            &self.id,
            &state,
            &account.account_id,
            account.display_name.as_deref(),
            now_ms(),
        ))?;
        tracing::info!(plugin = %self.id, "login externo confirmado por el plugin");
        Ok(format!("/auth/external/finish?token={token}"))
    }

    fn set_account_characters(&mut self, account_id: String, character_ids: Vec<i64>) -> R<u32> {
        self.identity_allowed()?;
        if account_id.is_empty() || account_id.len() > 200 || character_ids.len() > 1000 {
            return Err(wit::PluginError::Invalid(
                "account-id o character-ids".into(),
            ));
        }
        let sh = self.shared()?;
        let id = self.id.clone();
        let claimed = sh
            .rt
            .block_on(async {
                let mut in_guild = Vec::new();
                for bid in &character_ids {
                    if let Some(c) = characters::by_blizzard_id(&sh.db.read, *bid).await?
                        && c.in_guild
                    {
                        in_guild.push(c.id);
                    }
                }
                let actor = Actor::plugin(&id);
                let mut tx = sh.db.begin(&actor).await?;
                users::set_identity_characters(&mut tx, &id, &account_id, &in_guild).await?;
                let claimed = match users::by_identity(&sh.db.read, &id, &account_id).await? {
                    Some(user) => users::claim_identity_characters(&mut tx, user).await?,
                    None => 0,
                };
                tx.commit(&sh.db).await?;
                Ok::<_, DbError>(claimed)
            })
            .map_err(map_db)?;
        if claimed > 0 {
            tracing::info!(plugin = %self.id, claimed, "personajes reclamados con la cuenta externa");
        }
        Ok(claimed)
    }
}

impl State {
    /// `write:identity` pedida en el manifiesto y concedida en modo directo.
    fn identity_allowed(&self) -> R<()> {
        if !self.manifest.is_identity_provider() {
            return Err(wit::PluginError::PermissionDenied("write:identity".into()));
        }
        let sh = self.shared()?;
        let mode = self.block(plugins::effective_mode(
            &sh.db.read,
            &self.id,
            "write:identity",
            None,
        ))?;
        if mode == Some(GrantMode::Direct) {
            Ok(())
        } else {
            Err(wit::PluginError::PermissionDenied(
                "write:identity (hace falta modo directo)".into(),
            ))
        }
    }
}

impl logging::Host for State {
    fn log(&mut self, level: logging::Level, message: String) {
        let lvl = match level {
            logging::Level::Trace => "trace",
            logging::Level::Debug => "debug",
            logging::Level::Info => "info",
            logging::Level::Warn => "warn",
            logging::Level::Error => "error",
        };
        tracing::debug!(plugin = %self.id, level = lvl, "{message}");
        if let Ok(sh) = self.shared() {
            let _ = sh.rt.block_on(plugins::log(
                sh.db.write_pool(),
                &self.id,
                lvl,
                &message,
                now_ms(),
            ));
        }
    }
}
