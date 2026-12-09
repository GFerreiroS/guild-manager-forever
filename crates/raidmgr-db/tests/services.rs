//! Servicios de escritura: reglas del dominio, auditoría y outbox en la misma transacción.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use raidmgr_db::characters::{self, NewCharacter};
use raidmgr_db::{
    Actor, Area, Change, Db, events, external_login, guild, instances, lineup, notifications,
    principal, rosters, sessions, signups, users,
};
use raidmgr_domain::roster::RosterSpec;
use raidmgr_domain::signup::SignupInput;
use raidmgr_domain::{
    AccountStatus, DomainError, GrantMode, GuildRole, LockoutSource, MgmtRole, Region, Role,
    RoleSet, SignupStatus,
};

const SIZES: [u32; 3] = [10, 20, 40];

struct Fx {
    db: Db,
    _dir: tempfile::TempDir,
    sys: Actor,
}

async fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("s.db"), 2).await.unwrap();
    let sys = Actor::system();
    let mut tx = db.begin(&sys).await.unwrap();
    guild::save_settings(
        &mut tx,
        guild::SettingsInput {
            region: "eu".into(),
            guild_slug: "g".into(),
            guild_name: "G".into(),
            ruleset_id: None,
            timezone: "Europe/Madrid".into(),
            default_locale: "es".into(),
        },
    )
    .await
    .unwrap();
    guild::set_rank(&mut tx, 0, "GM", GuildRole::Gm)
        .await
        .unwrap();
    guild::set_rank(&mut tx, 1, "Oficial", GuildRole::Officer)
        .await
        .unwrap();
    guild::set_rank(&mut tx, 2, "Raider", GuildRole::Member)
        .await
        .unwrap();
    tx.commit(&db).await.unwrap();
    Fx { db, _dir: dir, sys }
}

impl Fx {
    async fn user(&self, n: i64) -> i64 {
        let mut tx = self.db.begin(&self.sys).await.unwrap();
        let u = users::register(
            &mut tx,
            &format!("user{n}"),
            Some("hash"),
            AccountStatus::Active,
            "password",
        )
        .await
        .unwrap();
        tx.commit(&self.db).await.unwrap();
        u.id
    }

    async fn character(&self, name: &str, rank: i64) -> i64 {
        let mut tx = self.db.begin(&self.sys).await.unwrap();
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
        tx.commit(&self.db).await.unwrap();
        c.id
    }

    /// Pj reclamado y aprobado por `user`.
    async fn claimed(&self, user: i64, name: &str, rank: i64) -> i64 {
        let id = self.character(name, rank).await;
        let ua = Actor::user(user, false, None);
        let mut tx = self.db.begin(&ua).await.unwrap();
        characters::request_claim(&mut tx, user, Region::Eu, name, "Test")
            .await
            .unwrap();
        tx.commit(&self.db).await.unwrap();
        let mut tx = self.db.begin(&self.sys).await.unwrap();
        characters::approve_claim(&mut tx, id).await.unwrap();
        tx.commit(&self.db).await.unwrap();
        id
    }

    async fn roster(&self, name: &str, size: u32) -> i64 {
        let mut tx = self.db.begin(&self.sys).await.unwrap();
        let r = rosters::create(
            &mut tx,
            RosterSpec {
                name: name.into(),
                size,
                min_tanks: 1,
                min_heals: 1,
            },
            &SIZES,
        )
        .await
        .unwrap();
        tx.commit(&self.db).await.unwrap();
        r.id
    }

    async fn add(&self, roster: i64, ch: i64, role: MgmtRole) -> Result<(), raidmgr_db::DbError> {
        let mut tx = self.db.begin(&self.sys).await.unwrap();
        rosters::add_member(
            &mut tx,
            roster,
            ch,
            RoleSet {
                tank: true,
                heal: false,
                dps: true,
            },
            role,
        )
        .await?;
        tx.commit(&self.db).await
    }

    async fn event(&self, roster: i64, instance: Option<i64>, starts_in_ms: i64) -> i64 {
        let mut tx = self.db.begin(&self.sys).await.unwrap();
        let id = events::create_event(
            &mut tx,
            roster,
            events::EventInput {
                instance_id: instance,
                title: None,
                starts_at: raidmgr_db::now_ms() + starts_in_ms,
                duration_min: 180,
                notes: None,
            },
        )
        .await
        .unwrap();
        tx.commit(&self.db).await.unwrap();
        id
    }

    async fn audit_count(&self, action: &str) -> i64 {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM audit_log WHERE action = ?")
            .bind(action)
            .fetch_one(&self.db.read)
            .await
            .unwrap()
    }

    async fn outbox_count(&self, kind: &str) -> i64 {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM outbox_event WHERE kind = ?")
            .bind(kind)
            .fetch_one(&self.db.read)
            .await
            .unwrap()
    }
}

fn domain(e: &raidmgr_db::DbError) -> DomainError {
    e.domain()
        .cloned()
        .unwrap_or_else(|| panic!("no es de dominio: {e}"))
}

const DAY: i64 = 86_400_000;

#[tokio::test]
async fn one_roster_per_size_with_readable_error() {
    let f = fx().await;
    let a = f.roster("Núcleo A", 20).await;
    let b = f.roster("Núcleo B", 20).await;
    let big = f.roster("Cuarenta", 40).await;
    let ch = f.character("Ada", 2).await;
    f.add(a, ch, MgmtRole::Member).await.unwrap();
    let err = domain(&f.add(b, ch, MgmtRole::Member).await.unwrap_err());
    assert_eq!(
        err,
        DomainError::AlreadyInRosterOfSize {
            roster_name: "Núcleo A".into()
        }
    );
    f.add(big, ch, MgmtRole::Member).await.unwrap();
    assert_eq!(
        domain(&f.add(a, ch, MgmtRole::Member).await.unwrap_err()),
        DomainError::AlreadyMember
    );
    assert_eq!(f.audit_count("roster_member.add").await, 2);
    assert_eq!(f.outbox_count("roster_member.joined").await, 2);
}

#[tokio::test]
async fn one_leader_and_vacancy_notifies_gm() {
    let f = fx().await;
    let gm_user = f.user(1).await;
    f.claimed(gm_user, "Jefa", 0).await;
    let r = f.roster("Raid", 20).await;
    let l1 = f.character("Uno", 2).await;
    let l2 = f.character("Dos", 2).await;
    f.add(r, l1, MgmtRole::Leader).await.unwrap();
    assert_eq!(
        domain(&f.add(r, l2, MgmtRole::Leader).await.unwrap_err()),
        DomainError::LeaderTaken
    );
    f.add(r, l2, MgmtRole::Member).await.unwrap();
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    assert_eq!(
        domain(
            &rosters::set_mgmt_role(&mut tx, r, l2, MgmtRole::Leader)
                .await
                .unwrap_err()
        ),
        DomainError::LeaderTaken
    );
    drop(tx);
    let before = notifications::unread_count(&f.db.read, gm_user)
        .await
        .unwrap();
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    rosters::remove_member(&mut tx, r, l1).await.unwrap();
    tx.commit(&f.db).await.unwrap();
    assert!(!rosters::has_leader(&f.db.read, r).await.unwrap());
    assert_eq!(
        notifications::unread_count(&f.db.read, gm_user)
            .await
            .unwrap(),
        before + 1
    );
    // Ahora sí se puede nombrar a otro.
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    rosters::set_mgmt_role(&mut tx, r, l2, MgmtRole::Leader)
        .await
        .unwrap();
    tx.commit(&f.db).await.unwrap();
    // La pertenencia cerrada se conserva.
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roster_member WHERE roster_id = ?")
        .bind(r)
        .fetch_one(&f.db.read)
        .await
        .unwrap();
    assert_eq!(rows, 2);
}

#[tokio::test]
async fn roster_size_locked_with_members() {
    let f = fx().await;
    let r = f.roster("R", 20).await;
    let ch = f.character("Ada", 2).await;
    f.add(r, ch, MgmtRole::Member).await.unwrap();
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let e = rosters::update(
        &mut tx,
        r,
        RosterSpec {
            name: "R".into(),
            size: 40,
            min_tanks: 0,
            min_heals: 0,
        },
        &SIZES,
    )
    .await
    .unwrap_err();
    assert_eq!(domain(&e), DomainError::RosterSizeLocked);
}

#[tokio::test]
async fn claim_flow_and_principal() {
    let f = fx().await;
    let u = f.user(7).await;
    let ua = Actor::user(u, false, None);
    let mut tx = f.db.begin(&ua).await.unwrap();
    let ch = characters::request_claim(&mut tx, u, Region::Eu, "nueva", "persona")
        .await
        .unwrap();
    tx.commit(&f.db).await.unwrap();
    assert_eq!(ch.claim_status, "pending");
    assert_eq!(ch.display(), "Nueva Persona");
    let p = principal::load(&f.db.read, u, false).await.unwrap();
    assert_eq!(p.guild_role, None, "un pendiente no da permisos");
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    characters::set_rank(&mut tx, ch.id, Some(1)).await.unwrap();
    characters::approve_claim(&mut tx, ch.id).await.unwrap();
    tx.commit(&f.db).await.unwrap();
    let p = principal::load(&f.db.read, u, false).await.unwrap();
    assert_eq!(p.guild_role, Some(GuildRole::Officer));
    // Otro usuario no puede reclamarlo.
    let other = f.user(8).await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let e = characters::request_claim(&mut tx, other, Region::Eu, "Nueva", "Persona")
        .await
        .unwrap_err();
    assert_eq!(domain(&e), DomainError::CharacterAlreadyClaimed);
}

#[tokio::test]
async fn signups_follow_the_rules() {
    let f = fx().await;
    let u = f.user(1).await;
    let r = f.roster("R", 20).await;
    let mine = f.claimed(u, "Mia", 2).await;
    let unclaimed = f.character("Libre", 2).await;
    f.add(r, mine, MgmtRole::Member).await.unwrap();
    f.add(r, unclaimed, MgmtRole::Member).await.unwrap();
    let e = f.event(r, None, DAY).await;
    let ua = Actor::user(u, false, None);
    let input = |s, role| SignupInput {
        status: s,
        role,
        comment: Some("  llego justo  ".into()),
    };

    let mut tx = f.db.begin(&ua).await.unwrap();
    let err = signups::set(
        &mut tx,
        u,
        e,
        mine,
        input(SignupStatus::Yes, Some(Role::Heal)),
    )
    .await
    .unwrap_err();
    assert_eq!(domain(&err), DomainError::RoleNotAllowed);
    let err = signups::set(
        &mut tx,
        u,
        e,
        unclaimed,
        input(SignupStatus::Yes, Some(Role::Dps)),
    )
    .await
    .unwrap_err();
    assert_eq!(domain(&err), DomainError::NotYourCharacter);
    signups::set(
        &mut tx,
        u,
        e,
        mine,
        input(SignupStatus::Late, Some(Role::Tank)),
    )
    .await
    .unwrap();
    signups::set(
        &mut tx,
        u,
        e,
        mine,
        input(SignupStatus::Yes, Some(Role::Dps)),
    )
    .await
    .unwrap();
    tx.commit(&f.db).await.unwrap();
    let list = signups::for_event(&f.db.read, e).await.unwrap();
    assert_eq!(list.len(), 1, "uno por pj y evento");
    assert_eq!(
        (list[0].status.as_str(), list[0].comment.as_deref()),
        ("yes", Some("llego justo"))
    );
    assert_eq!(f.audit_count("signup.set").await, 2);
    assert_eq!(f.outbox_count("signup.changed").await, 2);
}

#[tokio::test]
async fn volunteers_and_loans_respect_lockouts() {
    let f = fx().await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    instances::seed_forever(&mut tx).await.unwrap();
    tx.commit(&f.db).await.unwrap();
    let hyjal = instances::list(&f.db.read)
        .await
        .unwrap()
        .into_iter()
        .find(|i| i.name == "Hyjal Summit")
        .unwrap();
    let boss = instances::bosses(&f.db.read, hyjal.id).await.unwrap()[0].clone();

    let u = f.user(1).await;
    let r = f.roster("R", 20).await;
    let other = f.roster("Otro", 20).await;
    let outsider = f.claimed(u, "Fuera", 2).await;
    let locked = f.claimed(u, "Bloqueado", 2).await;
    f.add(other, outsider, MgmtRole::Member).await.unwrap();
    let ev = f.event(r, Some(hyjal.id), DAY).await;

    let mut tx = f.db.begin(&f.sys).await.unwrap();
    instances::record_kill(&mut tx, locked, boss.id, LockoutSource::Manual, None)
        .await
        .unwrap();
    tx.commit(&f.db).await.unwrap();
    assert!(
        instances::character_has_lockout(&f.db.read, locked, hyjal.id, raidmgr_db::now_ms())
            .await
            .unwrap()
    );

    let ua = Actor::user(u, false, None);
    let mut tx = f.db.begin(&ua).await.unwrap();
    let vol = SignupInput {
        status: SignupStatus::Yes,
        role: Some(Role::Heal),
        comment: None,
    };
    let err = signups::set(&mut tx, u, ev, locked, vol.clone())
        .await
        .unwrap_err();
    assert_eq!(domain(&err), DomainError::HasLockout);
    signups::set(&mut tx, u, ev, outsider, vol).await.unwrap();
    let err = signups::set(
        &mut tx,
        u,
        ev,
        outsider,
        SignupInput {
            status: SignupStatus::No,
            role: None,
            comment: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(domain(&err), DomainError::VolunteerCannotDecline);
    tx.commit(&f.db).await.unwrap();
    assert_eq!(
        signups::for_event(&f.db.read, ev).await.unwrap()[0].kind,
        "volunteer"
    );

    let mut tx = f.db.begin(&f.sys).await.unwrap();
    assert_eq!(
        domain(
            &lineup::add(&mut tx, ev, locked, Role::Dps)
                .await
                .unwrap_err()
        ),
        DomainError::HasLockout
    );
    let source = lineup::add(&mut tx, ev, outsider, Role::Heal)
        .await
        .unwrap();
    assert_eq!(source.as_str(), "loan");
    tx.commit(&f.db).await.unwrap();
    // El prestado recibe aviso y responde.
    assert!(
        notifications::list(&f.db.read, u, 10)
            .await
            .unwrap()
            .iter()
            .any(|n| n.kind == "notif-loan-request")
    );
    let mut tx = f.db.begin(&ua).await.unwrap();
    lineup::answer_loan(&mut tx, ev, outsider, false)
        .await
        .unwrap();
    assert_eq!(
        domain(
            &lineup::answer_loan(&mut tx, ev, outsider, true)
                .await
                .unwrap_err()
        ),
        DomainError::LoanAlreadyAnswered
    );
    tx.commit(&f.db).await.unwrap();
    let ev = events::get(&f.db.read, ev).await.unwrap().unwrap();
    let w = lineup::warnings(&f.db.read, &ev).await.unwrap();
    assert!(w.iter().any(|w| w.fluent_key() == "warn-loan-declined"));

    // Sin instancia no hay préstamos.
    let e2 = f.event(r, None, DAY).await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    assert_eq!(
        domain(
            &lineup::add(&mut tx, e2, outsider, Role::Dps)
                .await
                .unwrap_err()
        ),
        DomainError::LoanNeedsInstance
    );
}

#[tokio::test]
async fn lineup_capacity_and_publish() {
    let f = fx().await;
    let u = f.user(1).await;
    let r = f.roster("Diez", 10).await;
    let mut chars = Vec::new();
    for i in 0..11 {
        let name = format!(
            "Pj{}",
            ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"][i]
        );
        let ch = if i == 0 {
            f.claimed(u, &name, 2).await
        } else {
            f.character(&name, 2).await
        };
        f.add(r, ch, MgmtRole::Member).await.unwrap();
        chars.push(ch);
    }
    let e = f.event(r, None, DAY).await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    for ch in &chars[..10] {
        lineup::add(&mut tx, e, *ch, Role::Dps).await.unwrap();
    }
    assert_eq!(
        domain(
            &lineup::add(&mut tx, e, chars[10], Role::Dps)
                .await
                .unwrap_err()
        ),
        DomainError::LineupFull { size: 10 }
    );
    lineup::remove(&mut tx, e, chars[9]).await.unwrap();
    lineup::add(&mut tx, e, chars[10], Role::Tank)
        .await
        .unwrap();
    let warnings = lineup::publish(&mut tx, e).await.unwrap();
    tx.commit(&f.db).await.unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.fluent_key() == "warn-missing-heals")
    );
    assert_eq!(lineup::for_event(&f.db.read, e).await.unwrap().len(), 10);
    assert!(
        notifications::list(&f.db.read, u, 10)
            .await
            .unwrap()
            .iter()
            .any(|n| n.kind == "notif-lineup-published")
    );
    assert_eq!(f.outbox_count("lineup.published").await, 1);
    // La asistencia se marca cuando la raid ha empezado.
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let err = lineup::set_attendance(&mut tx, e, chars[0], raidmgr_domain::Attendance::Present)
        .await
        .unwrap_err();
    assert_eq!(domain(&err), DomainError::AttendanceTooEarly);
}

#[tokio::test]
async fn attendance_counts_marked_raids_in_the_window() {
    use raidmgr_domain::Attendance::{Excused, Late, NoShow, Present};
    let f = fx().await;
    let r = f.roster("R", 10).await;
    let a = f.character("Ana", 2).await;
    let b = f.character("Bea", 2).await;
    f.add(r, a, MgmtRole::Member).await.unwrap();
    f.add(r, b, MgmtRole::Member).await.unwrap();
    let recent = f.event(r, None, -DAY).await;
    let older = f.event(r, None, -2 * DAY).await;
    let outside = f.event(r, None, -70 * DAY).await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    for (e, ch, v) in [
        (recent, a, Present),
        (recent, b, Late),
        (older, a, NoShow),
        (older, b, Excused),
        (outside, a, Present),
    ] {
        lineup::add(&mut tx, e, ch, Role::Dps).await.unwrap();
        lineup::set_attendance(&mut tx, e, ch, v).await.unwrap();
    }
    tx.commit(&f.db).await.unwrap();

    let now = raidmgr_db::now_ms();
    let from = now - 8 * 7 * DAY;
    let by_char = lineup::attendance_for_roster(&f.db.read, r, from, now)
        .await
        .unwrap();
    let of = |ch: i64| by_char.iter().find(|(c, _)| *c == ch).unwrap().1;
    assert_eq!(
        (of(a).present, of(a).no_show, of(a).rate()),
        (1, 1, Some(50))
    );
    assert_eq!((of(b).late, of(b).excused, of(b).rate()), (1, 1, Some(100)));
    let mine = lineup::attendance_for_character(&f.db.read, a, from, now)
        .await
        .unwrap();
    assert_eq!(mine, vec![(r, of(a))]);
}

#[tokio::test]
async fn leaving_the_guild_closes_memberships_and_future_signups() {
    let f = fx().await;
    let u = f.user(1).await;
    let r = f.roster("R", 20).await;
    let ch = f.claimed(u, "Adios", 2).await;
    f.add(r, ch, MgmtRole::Leader).await.unwrap();
    let ev = f.event(r, None, DAY).await;
    let ua = Actor::user(u, false, None);
    let mut tx = f.db.begin(&ua).await.unwrap();
    signups::set(
        &mut tx,
        u,
        ev,
        ch,
        SignupInput {
            status: SignupStatus::Yes,
            role: Some(Role::Tank),
            comment: None,
        },
    )
    .await
    .unwrap();
    tx.commit(&f.db).await.unwrap();
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    lineup::add(&mut tx, ev, ch, Role::Tank).await.unwrap();
    characters::mark_left_guild(&mut tx, ch).await.unwrap();
    tx.commit(&f.db).await.unwrap();
    assert_eq!(rosters::members(&f.db.read, r).await.unwrap(), vec![]);
    assert_eq!(signups::for_event(&f.db.read, ev).await.unwrap(), vec![]);
    assert_eq!(lineup::for_event(&f.db.read, ev).await.unwrap(), vec![]);
    assert!(!rosters::has_leader(&f.db.read, r).await.unwrap());
    // El historial queda.
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM signup WHERE character_id = ?")
        .bind(ch)
        .fetch_one(&f.db.read)
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(f.outbox_count("character.left_guild").await, 1);
    assert_eq!(
        f.outbox_count("roster.leader_vacant").await,
        2,
        "al crear el roster y al irse el RL"
    );
}

#[tokio::test]
async fn series_materialize_once_and_respect_edits() {
    let f = fx().await;
    let r = f.roster("R", 20).await;
    let today = jiff::ZonedDateTime::now().date();
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let s = events::create_series(
        &mut tx,
        events::SeriesInput {
            roster_id: r,
            instance_id: None,
            title: Some("Hyjal".into()),
            weekday: 3,
            local_time: "22:00".into(),
            duration_min: 180,
            starts_on: today.to_string(),
            ends_on: None,
        },
        "Europe/Madrid",
        4,
    )
    .await
    .unwrap();
    tx.commit(&f.db).await.unwrap();
    let now = raidmgr_db::now_ms();
    let evs = events::between(&f.db.read, now - DAY, now + 40 * DAY, Some(r))
        .await
        .unwrap();
    assert!((4..=5).contains(&evs.len()), "{}", evs.len());
    assert!(evs.iter().all(|e| e.series_id == Some(s)));
    // Cancelar una ocurrencia y regenerar: no vuelve.
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    events::cancel_event(&mut tx, evs[0].id).await.unwrap();
    let created = events::materialize_all(&mut tx, "Europe/Madrid", 4)
        .await
        .unwrap();
    tx.commit(&f.db).await.unwrap();
    assert_eq!(created, 0);
    let again = events::between(&f.db.read, now - DAY, now + 40 * DAY, Some(r))
        .await
        .unwrap();
    assert_eq!(again.len(), evs.len());
    assert_eq!(again[0].status, "cancelled");
    let tz = raidmgr_domain::schedule::timezone("Europe/Madrid").unwrap();
    for e in &again {
        let local = raidmgr_domain::schedule::local_datetime(e.starts_at, &tz).unwrap();
        assert_eq!((local.hour(), local.minute()), (22, 0));
    }
}

#[tokio::test]
async fn tick_emits_starting_soon_and_finished_once() {
    let f = fx().await;
    let r = f.roster("R", 20).await;
    let soon = f.event(r, None, 30 * 60_000).await;
    let past = f.event(r, None, -4 * 3_600_000).await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    assert_eq!(events::tick(&mut tx, 60).await.unwrap(), 2);
    assert_eq!(events::tick(&mut tx, 60).await.unwrap(), 0);
    tx.commit(&f.db).await.unwrap();
    assert_eq!(
        events::get(&f.db.read, past).await.unwrap().unwrap().status,
        "done"
    );
    assert_eq!(
        events::get(&f.db.read, soon).await.unwrap().unwrap().status,
        "scheduled"
    );
    assert_eq!(f.outbox_count("event.starting_soon").await, 1);
    assert_eq!(f.outbox_count("event.finished").await, 1);
}

#[tokio::test]
async fn anonymize_keeps_audit_and_unclaims() {
    let f = fx().await;
    let u = f.user(1).await;
    let ch = f.claimed(u, "Borrar", 2).await;
    let export = users::export(&f.db.read, u).await.unwrap();
    assert_eq!(export["characters"].as_array().unwrap().len(), 1);
    let ua = Actor::user(u, false, None);
    let mut tx = f.db.begin(&ua).await.unwrap();
    users::anonymize(&mut tx, u).await.unwrap();
    tx.commit(&f.db).await.unwrap();
    let user = users::get(&f.db.read, u).await.unwrap().unwrap();
    assert!(user.username.is_none() && user.anonymized_at.is_some());
    assert_eq!(
        characters::get(&f.db.read, ch)
            .await
            .unwrap()
            .unwrap()
            .claim_status,
        "unclaimed"
    );
    assert_eq!(f.audit_count("user.anonymize").await, 1);
}

#[tokio::test]
async fn every_write_is_audited() {
    let f = fx().await;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log")
        .fetch_one(&f.db.read)
        .await
        .unwrap();
    // Ajustes + 3 rangos.
    assert_eq!(total, 4);
    let r = f.roster("R", 20).await;
    let ch = f.character("Ada", 2).await;
    f.add(r, ch, MgmtRole::Member).await.unwrap();
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT action, request_id FROM audit_log ORDER BY id")
            .fetch_all(&f.db.read)
            .await
            .unwrap();
    let actions: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert!(
        actions.ends_with(&["roster.create", "character.create", "roster_member.add"]),
        "{actions:?}"
    );
}

#[tokio::test]
async fn audited_writes_announce_their_area_after_commit() {
    let f = fx().await;
    let mut rx = f.db.subscribe();
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let u = users::register(&mut tx, "Vivo", None, AccountStatus::Pending, "password")
        .await
        .unwrap();
    // Nada se anuncia antes del commit.
    assert!(rx.try_recv().is_err());
    tx.commit(&f.db).await.unwrap();
    let mut got = Vec::new();
    while let Ok(c) = rx.try_recv() {
        got.push(c);
    }
    for c in [
        Change::Area(Area::Audit),
        Change::Area(Area::Users),
        Change::User(u.id),
    ] {
        assert!(got.contains(&c), "{c:?} en {got:?}");
    }
    assert!(!got.contains(&Change::Area(Area::Characters)), "{got:?}");

    // Una transacción que no se confirma no anuncia nada.
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    users::register(&mut tx, "Nadie", None, AccountStatus::Pending, "password")
        .await
        .unwrap();
    drop(tx);
    assert!(rx.try_recv().is_err());

    f.character("Pj", 2).await;
    let mut got = Vec::new();
    while let Ok(c) = rx.try_recv() {
        got.push(c);
    }
    assert!(got.contains(&Change::Area(Area::Characters)), "{got:?}");
    assert!(!got.contains(&Change::Area(Area::Users)), "{got:?}");
}

#[tokio::test]
async fn plugin_writes_install_off() {
    let f = fx().await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    raidmgr_db::plugins::register(
        &mut tx,
        "x/sync",
        "1.0.0",
        "0.1",
        "abc",
        &serde_json::json!({}),
        &["guild".into()],
        &["guild-sync".into(), "signups".into()],
    )
    .await
    .unwrap();
    tx.commit(&f.db).await.unwrap();
    let mode =
        |cap: &'static str| raidmgr_db::plugins::effective_mode(&f.db.read, "x/sync", cap, None);
    assert_eq!(mode("read:guild").await.unwrap(), Some(GrantMode::Direct));
    assert_eq!(
        mode("write:guild-sync").await.unwrap(),
        Some(GrantMode::Deny)
    );
    assert_eq!(mode("write:signups").await.unwrap(), Some(GrantMode::Deny));
}

#[tokio::test]
async fn job_errors_are_kept_until_the_next_good_run() {
    use raidmgr_db::plugins;
    let f = fx().await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    plugins::register(
        &mut tx,
        "x/jobs",
        "1.0.0",
        "0.1",
        "abc",
        &serde_json::json!({}),
        &[],
        &[],
    )
    .await
    .unwrap();
    tx.commit(&f.db).await.unwrap();
    let pool = f.db.write_pool();
    plugins::ensure_job(pool, "x/jobs", "sync", 10)
        .await
        .unwrap();
    plugins::job_ran(
        pool,
        "x/jobs",
        "sync",
        "error",
        Some("sin clave de secretos"),
        20,
        30,
    )
    .await
    .unwrap();
    let j = &plugins::jobs(&f.db.read, "x/jobs").await.unwrap()[0];
    assert_eq!(j.last_status.as_deref(), Some("error"));
    assert_eq!(j.last_error.as_deref(), Some("sin clave de secretos"));
    assert_eq!(
        plugins::failing_plugins(&f.db.read).await.unwrap(),
        ["x/jobs"]
    );

    plugins::job_ran(pool, "x/jobs", "sync", "ok", None, 40, 50)
        .await
        .unwrap();
    let j = &plugins::jobs(&f.db.read, "x/jobs").await.unwrap()[0];
    assert_eq!((j.last_error.as_deref(), j.next_run_at), (None, 50));
    assert_eq!(
        plugins::failing_plugins(&f.db.read).await.unwrap(),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn register_is_case_insensitive_and_pending_needs_approval() {
    let f = fx().await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let u = users::register(
        &mut tx,
        "Gabi",
        Some("h"),
        AccountStatus::Pending,
        "password",
    )
    .await
    .unwrap();
    assert_eq!(
        domain(
            &users::register(
                &mut tx,
                "gabi",
                Some("h"),
                AccountStatus::Pending,
                "password"
            )
            .await
            .unwrap_err()
        ),
        DomainError::UsernameTaken
    );
    assert_eq!(
        domain(
            &users::register(&mut tx, "a b", None, AccountStatus::Pending, "password")
                .await
                .unwrap_err()
        ),
        DomainError::BadUsername
    );
    tx.commit(&f.db).await.unwrap();
    assert_eq!(u.status, "pending");
    // Una cuenta pendiente no tiene sesión válida aunque exista el token.
    let now = raidmgr_db::now_ms();
    let token = sessions::create(f.db.write_pool(), u.id, now, 60_000)
        .await
        .unwrap();
    assert!(
        sessions::get(&f.db.read, &token, now)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(users::pending_count(&f.db.read).await.unwrap(), 1);
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    users::decide(&mut tx, u.id, true).await.unwrap();
    // Ya decidida: no se vuelve a decidir.
    assert!(users::decide(&mut tx, u.id, false).await.is_err());
    tx.commit(&f.db).await.unwrap();
    assert!(
        sessions::get(&f.db.read, &token, now)
            .await
            .unwrap()
            .is_some()
    );
    let c = users::credentials(&f.db.read, "GABI")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((c.user_id, c.status.as_str()), (u.id, "active"));
    assert_eq!(f.audit_count("user.register").await, 1);
    assert_eq!(f.audit_count("user.approve").await, 1);
}

#[tokio::test]
async fn identities_are_unique_and_the_last_login_method_stays() {
    let f = fx().await;
    let a = f.user(1).await;
    let mut tx = f.db.begin(&f.sys).await.unwrap();
    let b = users::register(&mut tx, "solo-externo", None, AccountStatus::Active, "p/x")
        .await
        .unwrap()
        .id;
    users::link_identity(&mut tx, a, "p/x", "42", Some("Thrall#1"))
        .await
        .unwrap();
    // Repetir el mismo vínculo no falla; otra cuenta del mismo proveedor, sí.
    users::link_identity(&mut tx, a, "p/x", "42", None)
        .await
        .unwrap();
    assert_eq!(
        domain(
            &users::link_identity(&mut tx, a, "p/x", "43", None)
                .await
                .unwrap_err()
        ),
        DomainError::IdentityTaken
    );
    assert_eq!(
        domain(
            &users::link_identity(&mut tx, b, "p/x", "42", None)
                .await
                .unwrap_err()
        ),
        DomainError::IdentityTaken
    );
    users::link_identity(&mut tx, b, "p/x", "77", None)
        .await
        .unwrap();
    // Sin contraseña, no puede quitar su única forma de entrar.
    assert_eq!(
        domain(&users::unlink_identity(&mut tx, b, "p/x").await.unwrap_err()),
        DomainError::LastLoginMethod
    );
    users::unlink_identity(&mut tx, a, "p/x").await.unwrap();
    tx.commit(&f.db).await.unwrap();
    assert_eq!(
        users::by_identity(&f.db.read, "p/x", "77").await.unwrap(),
        Some(b)
    );
    assert!(
        users::by_identity(&f.db.read, "p/x", "42")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn external_login_is_bound_to_provider_state_and_single_use() {
    let f = fx().await;
    let pool = f.db.write_pool();
    let now = raidmgr_db::now_ms();
    let state = external_login::start(pool, "p/x", None, now, 60_000)
        .await
        .unwrap();
    // Otro plugin no puede completar el intento de p/x.
    assert_eq!(
        domain(
            &external_login::complete(pool, "p/otro", &state, "42", None, now)
                .await
                .unwrap_err()
        ),
        DomainError::LoginExpired
    );
    let token = external_login::complete(pool, "p/x", &state, "42", Some("T#1"), now)
        .await
        .unwrap();
    // Solo una vez.
    assert!(
        external_login::complete(pool, "p/x", &state, "43", None, now)
            .await
            .is_err()
    );
    // Sin el state del navegador (cookie) no sirve el token.
    assert!(
        external_login::take(pool, "otro", &token, now)
            .await
            .is_err()
    );
    let done = external_login::take(pool, &state, &token, now)
        .await
        .unwrap();
    assert_eq!(
        (
            done.provider.as_str(),
            done.account_id.as_str(),
            done.link_user_id
        ),
        ("p/x", "42", None)
    );
    assert!(
        external_login::take(pool, &state, &token, now)
            .await
            .is_err()
    );
    // Caducado.
    let old = external_login::start(pool, "p/x", None, now - 120_000, 60_000)
        .await
        .unwrap();
    assert!(
        external_login::complete(pool, "p/x", &old, "42", None, now)
            .await
            .is_err()
    );
    assert_eq!(external_login::cleanup(pool, now).await.unwrap(), 1);
}
