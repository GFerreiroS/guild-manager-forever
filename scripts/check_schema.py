"""Valida migrations/0001_init.sql y las invariantes que documenta docs/03-modelo-datos.md."""
import sqlite3
import sys

path = sys.argv[1]
db = sqlite3.connect(":memory:")
db.execute("PRAGMA foreign_keys = ON")
db.executescript(open(path, encoding="utf-8").read())
db.execute("PRAGMA foreign_keys = ON")

results = []


def expect(ok_expected, label, sql, params=()):
    try:
        db.execute(sql, params)
        ok = True
        err = ""
    except sqlite3.Error as e:  # noqa: PERF203
        ok = False
        err = str(e)
    passed = ok == ok_expected
    results.append((passed, label, err))


T = 1_700_000_000_000
x = db.execute
x("INSERT INTO guild_settings (id, region, guild_slug, guild_name, timezone, updated_at) VALUES (1,'eu','g','G','Europe/Madrid',?)", (T,))
x("INSERT INTO guild_rank VALUES (0,'GM','gm'),(1,'Oficial','officer'),(2,'Miembro','member')")
x("INSERT INTO app_user (id, bnet_account_id, created_at) VALUES (1, 111, ?)", (T,))
x("""INSERT INTO game_character (id, region, name, surname, lookup_key, user_id, claim_status, claim_method, created_by, created_at, updated_at)
     VALUES (1,'eu','Thrall','Doomhammer','thrall-doomhammer',1,'approved','bnet','claim',?,?)""", (T, T))
x("""INSERT INTO game_character (id, region, name, surname, lookup_key, created_by, created_at, updated_at)
     VALUES (2,'eu','Jaina','Proudmoore','jaina-proudmoore','sync',?,?)""", (T, T))
for rid, name, size in [(1, 'A20', 20), (2, 'B20', 20), (3, 'C40', 40), (4, 'D10', 10)]:
    x("INSERT INTO roster (id, name, size, created_at) VALUES (?,?,?,?)", (rid, name, size, T))

member = "INSERT INTO roster_member (roster_id, roster_size, character_id, mgmt_role, can_dps, joined_at) VALUES (?,?,?,?,1,?)"
expect(True, "pj 1 entra en roster de 20 como RL", member, (1, 20, 1, 'leader', T))
expect(False, "pj 1 en un segundo roster de 20 (rechazado)", member, (2, 20, 1, 'member', T))
expect(True, "pj 1 en un roster de 40 a la vez", member, (3, 40, 1, 'member', T))
expect(True, "pj 1 en un roster de 10 a la vez", member, (4, 10, 1, 'member', T))
expect(False, "segundo RL en el roster 1 (rechazado)", member, (1, 20, 2, 'leader', T))
expect(False, "tamaño copiado que no coincide con el roster (rechazado)", member, (3, 20, 2, 'member', T))
expect(False, "pj 2 dos veces en el mismo roster", "INSERT INTO roster_member (roster_id, roster_size, character_id, joined_at) VALUES (1,20,2,?),(1,20,2,?)", (T, T))
expect(False, "pertenencia sin ningún rol posible (rechazado)",
       "INSERT INTO roster_member (roster_id, roster_size, character_id, can_tank, can_heal, can_dps, joined_at) VALUES (2,20,2,0,0,0,?)", (T,))
expect(True, "roster 2 sin RL es válido (pj 2 miembro)", member, (2, 20, 2, 'member', T))
expect(True, "baja del pj 1 en el roster 1",
       "UPDATE roster_member SET left_at = ?, left_reason = 'left' WHERE roster_id = 1 AND character_id = 1", (T + 1,))
expect(True, "tras la baja, el pj 1 puede entrar en otro roster de 20", member, (2, 20, 1, 'member', T + 2))
expect(False, "cambiar el tamaño de un roster con miembros (rechazado por la FK)", "UPDATE roster SET size = 40 WHERE id = 2")
expect(False, "mínimos mayores que el tamaño (rechazado)", "UPDATE roster SET min_tanks = 6, min_heals = 6 WHERE id = 4")

# Reclamo
expect(False, "pj 'approved' sin usuario (rechazado)",
       """INSERT INTO game_character (region, name, surname, lookup_key, claim_status, claim_method, created_by, created_at, updated_at)
          VALUES ('eu','X','Y','x-y','approved','bnet','sync',?,?)""", (T, T))
expect(False, "pj duplicado por región + nombre-apellido (rechazado)",
       """INSERT INTO game_character (region, name, surname, lookup_key, created_by, created_at, updated_at)
          VALUES ('eu','Thrall','Doomhammer','thrall-doomhammer','sync',?,?)""", (T, T))

# Eventos y sign-ups
x("INSERT INTO raid_event (id, roster_id, starts_at, duration_min, created_at, updated_at) VALUES (1, 2, ?, 180, ?, ?)", (T, T, T))
signup = "INSERT INTO signup (event_id, character_id, kind, status, role, created_at, updated_at) VALUES (?,?,?,?,?,?,?)"
expect(True, "sign-up 'no' sin rol", signup, (1, 2, 'member', 'no', None, T, T))
expect(False, "sign-up 'yes' sin rol (rechazado)", signup, (1, 1, 'member', 'yes', None, T, T))
expect(False, "voluntario con 'no' (rechazado)", signup, (1, 1, 'volunteer', 'no', None, T, T))
expect(True, "voluntario con 'bench' y rol", signup, (1, 1, 'volunteer', 'bench', 'heal', T, T))
expect(False, "estado de sign-up inválido (rechazado)", signup, (1, 1, 'member', 'maybe', 'dps', T, T))

slot = "INSERT INTO lineup_slot (event_id, character_id, role, source, loan_status, added_at) VALUES (?,?,?,?,?,?)"
expect(False, "préstamo sin estado (rechazado)", slot, (1, 1, 'dps', 'loan', None, T))
expect(True, "préstamo pendiente", slot, (1, 1, 'dps', 'loan', 'pending', T))
expect(False, "miembro con estado de préstamo (rechazado)", slot, (1, 2, 'dps', 'member', 'pending', T))

# Series
x("INSERT INTO event_series (id, roster_id, weekday, local_time, duration_min, starts_on, created_at) VALUES (1, 2, 3, '22:00', 180, '2026-12-09', ?)", (T,))
occ = "INSERT INTO raid_event (roster_id, series_id, occurrence_date, starts_at, duration_min, created_at, updated_at) VALUES (2,1,?,?,180,?,?)"
expect(True, "ocurrencia de la serie", occ, ('2026-12-09', T, T, T))
expect(False, "ocurrencia duplicada (rechazada)", occ, ('2026-12-09', T, T, T))
expect(True, "ON CONFLICT DO NOTHING no falla",
       occ.replace("VALUES", "VALUES").rstrip() + " ON CONFLICT DO NOTHING", ('2026-12-09', T, T, T))
expect(False, "hora local mal formada (rechazada)",
       "INSERT INTO event_series (roster_id, weekday, local_time, duration_min, starts_on, created_at) VALUES (2, 3, '9pm', 180, '2026-12-09', ?)", (T,))

# Plugins
x("INSERT INTO plugin (id, version, api_version, wasm_sha256, manifest_json, installed_at, updated_at) VALUES ('raidmgr/wcl','0.1.0','0.1','abc','{}',?,?)", (T, T))
grant = "INSERT INTO plugin_grant (plugin_id, capability, roster_id, mode, granted_at) VALUES ('raidmgr/wcl','write:lockouts',?,?,?)"
expect(True, "concesión global", grant, (None, 'propose', T))
expect(False, "concesión global duplicada (rechazada)", grant, (None, 'direct', T))
expect(True, "override de concesión por roster", grant, (2, 'direct', T))

# Auditoría append-only
x("INSERT INTO audit_log (at, actor_kind, actor_user_id, action) VALUES (?, 'user', 1, 'test')", (T,))
expect(False, "UPDATE en auditoría (rechazado)", "UPDATE audit_log SET action = 'x'")
expect(False, "DELETE en auditoría (rechazado)", "DELETE FROM audit_log")
expect(False, "auditoría de usuario sin usuario (rechazado)", "INSERT INTO audit_log (at, actor_kind, action) VALUES (?, 'user', 'x')", (T,))

failed = [r for r in results if not r[0]]
for passed, label, err in results:
    print(("OK   " if passed else "FAIL ") + label + (f"  [{err}]" if err and not passed else ""))
print(f"\n{len(results) - len(failed)}/{len(results)} comprobaciones correctas")
sys.exit(1 if failed else 0)
