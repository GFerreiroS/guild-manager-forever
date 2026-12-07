//! Cada restricción del esquema rechaza lo que debe (antes `scripts/check_schema.py`).
//! Se escribe SQL directo, saltándose la capa de dominio, para probar la red de seguridad.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use raidmgr_db::Db;
use sqlx::SqlitePool;

const T: i64 = 1_700_000_000_000;

async fn setup() -> (Db, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("c.db"), 1).await.unwrap();
    let p = db.write_pool();
    for sql in [
        "INSERT INTO guild_settings (id, region, guild_slug, guild_name, timezone, updated_at) VALUES (1,'eu','g','G','Europe/Madrid',1700000000000)",
        "INSERT INTO guild_rank VALUES (0,'GM','gm'),(1,'Oficial','officer'),(2,'Miembro','member')",
        "INSERT INTO app_user (id, bnet_account_id, created_at) VALUES (1, 111, 1700000000000)",
        "INSERT INTO game_character (id, region, name, surname, lookup_key, user_id, claim_status, claim_method, created_by, created_at, updated_at)
         VALUES (1,'eu','Thrall','Doomhammer','thrall-doomhammer',1,'approved','bnet','claim',1700000000000,1700000000000)",
        "INSERT INTO game_character (id, region, name, surname, lookup_key, created_by, created_at, updated_at)
         VALUES (2,'eu','Jaina','Proudmoore','jaina-proudmoore','sync',1700000000000,1700000000000)",
        "INSERT INTO roster (id, name, size, created_at) VALUES (1,'A20',20,1700000000000),(2,'B20',20,1700000000000),(3,'C40',40,1700000000000),(4,'D10',10,1700000000000)",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned())).execute(p).await.unwrap();
    }
    (db, dir)
}

async fn ok(p: &SqlitePool, label: &str, sql: &str) {
    if let Err(e) = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(p)
        .await
    {
        panic!("debía aceptarse: {label}: {e}");
    }
}

async fn rejected(p: &SqlitePool, label: &str, sql: &str) {
    assert!(
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(p)
            .await
            .is_err(),
        "debía rechazarse: {label}"
    );
}

fn member(roster: i64, size: i64, ch: i64, role: &str, at: i64) -> String {
    format!(
        "INSERT INTO roster_member (roster_id, roster_size, character_id, mgmt_role, can_dps, joined_at) VALUES ({roster},{size},{ch},'{role}',1,{at})"
    )
}

#[tokio::test]
async fn roster_membership_constraints() {
    let (db, _d) = setup().await;
    let p = db.write_pool();
    ok(
        p,
        "pj 1 entra en roster de 20 como RL",
        &member(1, 20, 1, "leader", T),
    )
    .await;
    rejected(
        p,
        "pj 1 en un segundo roster de 20",
        &member(2, 20, 1, "member", T),
    )
    .await;
    ok(
        p,
        "pj 1 en un roster de 40 a la vez",
        &member(3, 40, 1, "member", T),
    )
    .await;
    ok(
        p,
        "pj 1 en un roster de 10 a la vez",
        &member(4, 10, 1, "member", T),
    )
    .await;
    rejected(
        p,
        "segundo RL en el roster 1",
        &member(1, 20, 2, "leader", T),
    )
    .await;
    rejected(
        p,
        "tamaño copiado que no coincide",
        &member(3, 20, 2, "member", T),
    )
    .await;
    rejected(p, "pj 2 dos veces en el mismo roster",
        "INSERT INTO roster_member (roster_id, roster_size, character_id, joined_at) VALUES (1,20,2,1),(1,20,2,1)").await;
    rejected(p, "pertenencia sin ningún rol posible",
        "INSERT INTO roster_member (roster_id, roster_size, character_id, can_tank, can_heal, can_dps, joined_at) VALUES (2,20,2,0,0,0,1)").await;
    ok(
        p,
        "roster 2 sin RL es válido",
        &member(2, 20, 2, "member", T),
    )
    .await;
    ok(p, "baja del pj 1 en el roster 1",
        &format!("UPDATE roster_member SET left_at = {}, left_reason = 'left' WHERE roster_id = 1 AND character_id = 1", T + 1)).await;
    ok(
        p,
        "tras la baja, el pj 1 entra en otro roster de 20",
        &member(2, 20, 1, "member", T + 2),
    )
    .await;
    rejected(
        p,
        "cambiar el tamaño de un roster con miembros",
        "UPDATE roster SET size = 40 WHERE id = 2",
    )
    .await;
    rejected(
        p,
        "mínimos mayores que el tamaño",
        "UPDATE roster SET min_tanks = 6, min_heals = 6 WHERE id = 4",
    )
    .await;
    rejected(
        p,
        "baja sin motivo",
        "UPDATE roster_member SET left_at = 1700000000005 WHERE roster_id = 4",
    )
    .await;
}

#[tokio::test]
async fn character_constraints() {
    let (db, _d) = setup().await;
    let p = db.write_pool();
    rejected(p, "pj 'approved' sin usuario",
        "INSERT INTO game_character (region, name, surname, lookup_key, claim_status, claim_method, created_by, created_at, updated_at)
         VALUES ('eu','X','Y','x-y','approved','bnet','sync',1,1)").await;
    rejected(p, "pj duplicado por región + nombre-apellido",
        "INSERT INTO game_character (region, name, surname, lookup_key, created_by, created_at, updated_at)
         VALUES ('eu','Thrall','Doomhammer','thrall-doomhammer','sync',1,1)").await;
    ok(p, "mismo nombre en otra región",
        "INSERT INTO game_character (region, name, surname, lookup_key, created_by, created_at, updated_at)
         VALUES ('us','Thrall','Doomhammer','thrall-doomhammer','sync',1,1)").await;
    rejected(
        p,
        "pendiente sin usuario",
        "UPDATE game_character SET claim_status = 'pending' WHERE id = 2",
    )
    .await;
    rejected(
        p,
        "fuera de la guild sin fecha",
        "UPDATE game_character SET in_guild = 0 WHERE id = 2",
    )
    .await;
    rejected(
        p,
        "aprobado sin método",
        "UPDATE game_character SET claim_method = NULL WHERE id = 1",
    )
    .await;
}

#[tokio::test]
async fn event_signup_and_lineup_constraints() {
    let (db, _d) = setup().await;
    let p = db.write_pool();
    ok(p, "evento", "INSERT INTO raid_event (id, roster_id, starts_at, duration_min, created_at, updated_at) VALUES (1, 2, 1, 180, 1, 1)").await;
    let signup = |c: i64, kind: &str, status: &str, role: &str| {
        format!(
            "INSERT INTO signup (event_id, character_id, kind, status, role, created_at, updated_at) VALUES (1,{c},'{kind}','{status}',{role},1,1)"
        )
    };
    ok(
        p,
        "sign-up 'no' sin rol",
        &signup(2, "member", "no", "NULL"),
    )
    .await;
    rejected(
        p,
        "sign-up 'yes' sin rol",
        &signup(1, "member", "yes", "NULL"),
    )
    .await;
    rejected(
        p,
        "voluntario con 'no'",
        &signup(1, "volunteer", "no", "NULL"),
    )
    .await;
    rejected(p, "estado inválido", &signup(1, "member", "maybe", "'dps'")).await;
    ok(
        p,
        "voluntario con 'bench' y rol",
        &signup(1, "volunteer", "bench", "'heal'"),
    )
    .await;
    rejected(
        p,
        "comentario de más de 500",
        &format!(
            "UPDATE signup SET comment = '{}' WHERE character_id = 1",
            "x".repeat(501)
        ),
    )
    .await;
    let slot = |c: i64, source: &str, loan: &str| {
        format!(
            "INSERT INTO lineup_slot (event_id, character_id, role, source, loan_status, added_at) VALUES (1,{c},'dps','{source}',{loan},1)"
        )
    };
    rejected(p, "préstamo sin estado", &slot(1, "loan", "NULL")).await;
    ok(p, "préstamo pendiente", &slot(1, "loan", "'pending'")).await;
    rejected(
        p,
        "miembro con estado de préstamo",
        &slot(2, "member", "'pending'"),
    )
    .await;
    rejected(
        p,
        "pj dos veces en la convocatoria",
        &slot(1, "loan", "'pending'"),
    )
    .await;
}

#[tokio::test]
async fn series_constraints() {
    let (db, _d) = setup().await;
    let p = db.write_pool();
    ok(p, "serie", "INSERT INTO event_series (id, roster_id, weekday, local_time, duration_min, starts_on, created_at) VALUES (1, 2, 3, '22:00', 180, '2026-12-09', 1)").await;
    let occ = "INSERT INTO raid_event (roster_id, series_id, occurrence_date, starts_at, duration_min, created_at, updated_at) VALUES (2,1,'2026-12-09',1,180,1,1)";
    ok(p, "ocurrencia de la serie", occ).await;
    rejected(p, "ocurrencia duplicada", occ).await;
    ok(
        p,
        "ON CONFLICT DO NOTHING no falla",
        &format!("{occ} ON CONFLICT DO NOTHING"),
    )
    .await;
    rejected(p, "hora local mal formada",
        "INSERT INTO event_series (roster_id, weekday, local_time, duration_min, starts_on, created_at) VALUES (2, 3, '9pm', 180, '2026-12-09', 1)").await;
    rejected(p, "día fuera de rango",
        "INSERT INTO event_series (roster_id, weekday, local_time, duration_min, starts_on, created_at) VALUES (2, 8, '21:00', 180, '2026-12-09', 1)").await;
    rejected(p, "ocurrencia sin fecha",
        "INSERT INTO raid_event (roster_id, series_id, starts_at, duration_min, created_at, updated_at) VALUES (2,1,1,180,1,1)").await;
}

#[tokio::test]
async fn plugin_and_audit_constraints() {
    let (db, _d) = setup().await;
    let p = db.write_pool();
    ok(p, "plugin", "INSERT INTO plugin (id, version, api_version, wasm_sha256, manifest_json, installed_at, updated_at) VALUES ('raidmgr/wcl','0.1.0','0.1','abc','{}',1,1)").await;
    let grant = |roster: &str, mode: &str| {
        format!(
            "INSERT INTO plugin_grant (plugin_id, capability, roster_id, mode, granted_at) VALUES ('raidmgr/wcl','write:lockouts',{roster},'{mode}',1)"
        )
    };
    ok(p, "concesión global", &grant("NULL", "propose")).await;
    rejected(p, "concesión global duplicada", &grant("NULL", "direct")).await;
    ok(p, "override por roster", &grant("2", "direct")).await;
    rejected(p, "modo inválido", &grant("3", "maybe")).await;
    ok(p, "auditoría", "INSERT INTO audit_log (at, actor_kind, actor_user_id, action) VALUES (1, 'user', 1, 'test')").await;
    rejected(
        p,
        "UPDATE en auditoría",
        "UPDATE audit_log SET action = 'x'",
    )
    .await;
    rejected(p, "DELETE en auditoría", "DELETE FROM audit_log").await;
    rejected(
        p,
        "auditoría de usuario sin usuario",
        "INSERT INTO audit_log (at, actor_kind, action) VALUES (1, 'user', 'x')",
    )
    .await;
    rejected(
        p,
        "auditoría de plugin sin plugin",
        "INSERT INTO audit_log (at, actor_kind, action) VALUES (1, 'plugin', 'x')",
    )
    .await;
    ok(p, "propuesta", "INSERT INTO proposal (plugin_id, action, payload_json, created_at) VALUES ('raidmgr/wcl','x','{}',1)").await;
    rejected(
        p,
        "propuesta decidida sin fecha",
        "UPDATE proposal SET status = 'accepted'",
    )
    .await;
}

#[tokio::test]
async fn pragmas_are_set() {
    let (db, _d) = setup().await;
    let fk: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(fk, 1);
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&db.read)
        .await
        .unwrap();
    assert_eq!(mode, "wal");
}
