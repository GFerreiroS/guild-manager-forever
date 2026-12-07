-- 0001_init.sql · Esquema inicial (BORRADOR v0.1)
--
-- Convenciones:
--   * Fechas y horas: INTEGER, milisegundos Unix en UTC (columnas *_at).
--   * Fechas locales de la guild (sin hora): TEXT 'YYYY-MM-DD'. Horas locales: TEXT 'HH:MM'.
--   * Booleanos: INTEGER 0/1 con CHECK.
--   * JSON: TEXT (columnas *_json), validado en la aplicación.
--   * Nada se borra: las bajas se cierran con *_at o con un estado.
--
-- PRAGMAs que la aplicación debe fijar en CADA conexión (no se guardan en el archivo):
--   PRAGMA foreign_keys = ON;
--   PRAGMA busy_timeout = 5000;
--   PRAGMA synchronous = NORMAL;
-- Y una vez al crear la base de datos:
--   PRAGMA journal_mode = WAL;

------------------------------------------------------------------------------
-- Guild y configuración
------------------------------------------------------------------------------

CREATE TABLE guild_settings (
    id                  INTEGER PRIMARY KEY CHECK (id = 1),          -- fila única
    region              TEXT    NOT NULL CHECK (region IN ('eu', 'us', 'kr', 'tw')),
    guild_slug          TEXT    NOT NULL,
    guild_name          TEXT    NOT NULL,
    ruleset_id          INTEGER,                                     -- 1 PvP, 2 Normal, 3 RP, 15 RP PvP (EU/US)
    timezone            TEXT    NOT NULL,                            -- IANA, p. ej. 'Europe/Madrid'; la fija el GM
    default_locale      TEXT    NOT NULL DEFAULT 'es'
                                CHECK (default_locale IN ('es', 'en', 'de', 'fr', 'it', 'pt', 'ru')),
    updated_at          INTEGER NOT NULL
);

-- Mapeo de rangos de la guild a roles de la aplicación.
CREATE TABLE guild_rank (
    rank_index          INTEGER PRIMARY KEY CHECK (rank_index BETWEEN 0 AND 9),
    name                TEXT    NOT NULL,
    app_role            TEXT    NOT NULL CHECK (app_role IN ('gm', 'officer', 'member'))
);

------------------------------------------------------------------------------
-- Usuarios y personajes
------------------------------------------------------------------------------

CREATE TABLE app_user (
    id                  INTEGER PRIMARY KEY,
    bnet_account_id     INTEGER UNIQUE,                              -- NULL tras borrado RGPD
    battletag           TEXT,
    discord_user_id     TEXT    UNIQUE,                              -- vinculación opcional (F2)
    locale              TEXT    CHECK (locale IS NULL OR locale IN ('es', 'en', 'de', 'fr', 'it', 'pt', 'ru')),
    created_at          INTEGER NOT NULL,
    last_login_at       INTEGER,
    anonymized_at       INTEGER                                      -- RGPD: datos personales borrados
);

CREATE TABLE game_character (
    id                  INTEGER PRIMARY KEY,
    region              TEXT    NOT NULL CHECK (region IN ('eu', 'us', 'kr', 'tw')),
    name                TEXT    NOT NULL,
    surname             TEXT    NOT NULL,
    lookup_key          TEXT    NOT NULL,                            -- 'nombre-apellido' en minúsculas
    blizzard_id         INTEGER UNIQUE,                              -- id del perfil; estable ante renombres
    addon_guid          TEXT    UNIQUE,                              -- GUID visto por el addon (F3)
    class_id            INTEGER,
    level               INTEGER CHECK (level IS NULL OR level > 0),
    user_id             INTEGER REFERENCES app_user (id),
    claim_status        TEXT    NOT NULL DEFAULT 'unclaimed'
                                CHECK (claim_status IN ('unclaimed', 'pending', 'approved')),
    claim_method        TEXT    CHECK (claim_method IN ('bnet', 'officer')),
    claimed_at          INTEGER,
    in_guild            INTEGER NOT NULL DEFAULT 1 CHECK (in_guild IN (0, 1)),
    guild_rank_index    INTEGER REFERENCES guild_rank (rank_index),
    left_guild_at       INTEGER,
    created_by          TEXT    NOT NULL CHECK (created_by IN ('sync', 'officer', 'claim')),
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    UNIQUE (region, lookup_key),
    -- 'unclaimed' sin usuario; 'pending' y 'approved' con usuario.
    CHECK ((claim_status = 'unclaimed') = (user_id IS NULL)),
    -- solo los aprobados tienen método.
    CHECK ((claim_status = 'approved') = (claim_method IS NOT NULL)),
    CHECK ((in_guild = 1) = (left_guild_at IS NULL))
);

CREATE INDEX ix_character_user ON game_character (user_id) WHERE user_id IS NOT NULL;

------------------------------------------------------------------------------
-- Rosters y pertenencias
------------------------------------------------------------------------------

CREATE TABLE roster (
    id                  INTEGER PRIMARY KEY,
    name                TEXT    NOT NULL UNIQUE,
    size                INTEGER NOT NULL CHECK (size > 0),           -- tamaños permitidos en la config (10/20/40)
    min_tanks           INTEGER NOT NULL DEFAULT 0 CHECK (min_tanks >= 0),
    min_heals           INTEGER NOT NULL DEFAULT 0 CHECK (min_heals >= 0),
    created_at          INTEGER NOT NULL,
    archived_at         INTEGER,
    UNIQUE (id, size),                                               -- destino de la FK compuesta
    CHECK (min_tanks + min_heals <= size)
);

CREATE TABLE roster_member (
    id                  INTEGER PRIMARY KEY,
    roster_id           INTEGER NOT NULL,
    roster_size         INTEGER NOT NULL,                            -- copia de roster.size (ver FK compuesta)
    character_id        INTEGER NOT NULL REFERENCES game_character (id),
    mgmt_role           TEXT    NOT NULL DEFAULT 'member'
                                CHECK (mgmt_role IN ('leader', 'officer', 'member')),
    can_tank            INTEGER NOT NULL DEFAULT 0 CHECK (can_tank IN (0, 1)),
    can_heal            INTEGER NOT NULL DEFAULT 0 CHECK (can_heal IN (0, 1)),
    can_dps             INTEGER NOT NULL DEFAULT 1 CHECK (can_dps IN (0, 1)),
    joined_at           INTEGER NOT NULL,
    left_at             INTEGER,
    left_reason         TEXT    CHECK (left_reason IN ('removed', 'left', 'left_guild', 'roster_archived')),
    FOREIGN KEY (roster_id, roster_size) REFERENCES roster (id, size),
    CHECK (can_tank + can_heal + can_dps >= 1),
    CHECK (left_at IS NULL OR left_at >= joined_at),
    CHECK ((left_at IS NULL) = (left_reason IS NULL))
);

-- Invariante: un personaje, como máximo una pertenencia activa por tamaño.
CREATE UNIQUE INDEX ux_member_one_per_size
    ON roster_member (character_id, roster_size) WHERE left_at IS NULL;

-- Invariante: como máximo un RL activo por roster.
CREATE UNIQUE INDEX ux_member_one_leader
    ON roster_member (roster_id) WHERE mgmt_role = 'leader' AND left_at IS NULL;

-- Un personaje no puede estar dos veces activo en el mismo roster.
CREATE UNIQUE INDEX ux_member_once_per_roster
    ON roster_member (roster_id, character_id) WHERE left_at IS NULL;

CREATE INDEX ix_member_character ON roster_member (character_id);

------------------------------------------------------------------------------
-- Instancias, bosses y lockouts
------------------------------------------------------------------------------

CREATE TABLE instance (
    id                  INTEGER PRIMARY KEY,
    name                TEXT    NOT NULL UNIQUE,
    size                INTEGER NOT NULL CHECK (size > 0),
    reset_period_days   INTEGER NOT NULL CHECK (reset_period_days > 0),  -- 7 = semanal
    reset_anchor_at     INTEGER NOT NULL,                                 -- un instante de reset conocido (UTC ms)
    lockout_group       TEXT,                                             -- instancias con lockout compartido
    active              INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1))
);

CREATE TABLE boss (
    id                  INTEGER PRIMARY KEY,
    instance_id         INTEGER NOT NULL REFERENCES instance (id),
    name                TEXT    NOT NULL,
    ordinal             INTEGER NOT NULL CHECK (ordinal > 0),
    UNIQUE (instance_id, ordinal),
    UNIQUE (instance_id, name)
);

-- Un boss muerto por un pj en un periodo, según una fuente.
CREATE TABLE lockout_kill (
    character_id        INTEGER NOT NULL REFERENCES game_character (id),
    boss_id             INTEGER NOT NULL REFERENCES boss (id),
    period_start_at     INTEGER NOT NULL,
    source              TEXT    NOT NULL CHECK (source IN ('wcl', 'addon', 'blizzard', 'manual')),
    killed_at           INTEGER,
    observed_at         INTEGER NOT NULL,
    PRIMARY KEY (character_id, boss_id, period_start_at, source)
);

CREATE INDEX ix_lockout_period ON lockout_kill (character_id, period_start_at);

------------------------------------------------------------------------------
-- Eventos, sign-ups y convocatoria
------------------------------------------------------------------------------

CREATE TABLE event_series (
    id                  INTEGER PRIMARY KEY,
    roster_id           INTEGER NOT NULL REFERENCES roster (id),
    instance_id         INTEGER REFERENCES instance (id),
    title               TEXT,
    weekday             INTEGER NOT NULL CHECK (weekday BETWEEN 1 AND 7),      -- ISO: 1 = lunes
    local_time          TEXT    NOT NULL CHECK (local_time GLOB '[0-2][0-9]:[0-5][0-9]'),
    duration_min        INTEGER NOT NULL CHECK (duration_min > 0),
    starts_on           TEXT    NOT NULL,                                       -- fecha local
    ends_on             TEXT,
    created_by          INTEGER REFERENCES app_user (id),
    created_at          INTEGER NOT NULL,
    archived_at         INTEGER,
    CHECK (ends_on IS NULL OR ends_on >= starts_on)
);

CREATE TABLE raid_event (
    id                  INTEGER PRIMARY KEY,
    roster_id           INTEGER NOT NULL REFERENCES roster (id),
    series_id           INTEGER REFERENCES event_series (id),
    occurrence_date     TEXT,                                -- fecha local de la ocurrencia de la serie
    instance_id         INTEGER REFERENCES instance (id),
    title               TEXT,
    starts_at           INTEGER NOT NULL,
    duration_min        INTEGER NOT NULL CHECK (duration_min > 0),
    status              TEXT    NOT NULL DEFAULT 'scheduled'
                                CHECK (status IN ('scheduled', 'cancelled', 'done')),
    lineup_published_at INTEGER,
    notes               TEXT,
    created_by          INTEGER REFERENCES app_user (id),
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    -- El generador inserta con ON CONFLICT DO NOTHING: una ocurrencia editada o cancelada no se regenera.
    UNIQUE (series_id, occurrence_date),
    CHECK ((series_id IS NULL) = (occurrence_date IS NULL))
);

CREATE INDEX ix_event_roster_start ON raid_event (roster_id, starts_at);
CREATE INDEX ix_event_start ON raid_event (starts_at);

CREATE TABLE signup (
    event_id            INTEGER NOT NULL REFERENCES raid_event (id),
    character_id        INTEGER NOT NULL REFERENCES game_character (id),
    kind                TEXT    NOT NULL DEFAULT 'member' CHECK (kind IN ('member', 'volunteer')),
    status              TEXT    NOT NULL CHECK (status IN ('yes', 'no', 'late', 'tentative', 'bench')),
    role                TEXT    CHECK (role IN ('tank', 'heal', 'dps')),
    comment             TEXT    CHECK (comment IS NULL OR length(comment) <= 500),
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    withdrawn_at        INTEGER,                             -- retirado (p. ej. el pj salió de la guild)
    PRIMARY KEY (event_id, character_id),
    CHECK (status = 'no' OR role IS NOT NULL),
    CHECK (kind = 'member' OR status <> 'no')
);

CREATE TABLE lineup_slot (
    event_id            INTEGER NOT NULL REFERENCES raid_event (id),
    character_id        INTEGER NOT NULL REFERENCES game_character (id),
    role                TEXT    NOT NULL CHECK (role IN ('tank', 'heal', 'dps')),
    source              TEXT    NOT NULL CHECK (source IN ('member', 'loan')),
    loan_status         TEXT    CHECK (loan_status IN ('pending', 'accepted', 'declined')),
    attendance          TEXT    CHECK (attendance IN ('present', 'late', 'no_show', 'excused')),
    added_by            INTEGER REFERENCES app_user (id),
    added_at            INTEGER NOT NULL,
    removed_at          INTEGER,                             -- sacado de la convocatoria (se conserva)
    PRIMARY KEY (event_id, character_id),
    CHECK ((source = 'loan') = (loan_status IS NOT NULL))
);

------------------------------------------------------------------------------
-- Notificaciones dentro de la web
------------------------------------------------------------------------------

CREATE TABLE notification (
    id                  INTEGER PRIMARY KEY,
    user_id             INTEGER NOT NULL REFERENCES app_user (id),
    kind                TEXT    NOT NULL,                    -- clave Fluent, p. ej. 'notif-loan-request'
    params_json         TEXT    NOT NULL DEFAULT '{}',
    link                TEXT,
    created_at          INTEGER NOT NULL,
    read_at             INTEGER
);

CREATE INDEX ix_notification_unread ON notification (user_id, created_at) WHERE read_at IS NULL;

------------------------------------------------------------------------------
-- Plugins
------------------------------------------------------------------------------

CREATE TABLE plugin (
    id                  TEXT    PRIMARY KEY,                 -- 'editor/nombre'
    version             TEXT    NOT NULL,
    api_version         TEXT    NOT NULL,                    -- versión del contrato WIT ('0.1')
    wasm_sha256         TEXT    NOT NULL,
    signature           TEXT,                                -- firma del editor (marketplace)
    manifest_json       TEXT    NOT NULL,
    source              TEXT    NOT NULL DEFAULT 'manual' CHECK (source IN ('manual', 'marketplace')),
    enabled             INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    installed_by        INTEGER REFERENCES app_user (id),    -- NULL si se copió a mano
    installed_at        INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    disabled_reason     TEXT
);

-- Lo que el GM concede. roster_id NULL = global.
CREATE TABLE plugin_grant (
    id                  INTEGER PRIMARY KEY,
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    capability          TEXT    NOT NULL,                    -- p. ej. 'read:characters', 'write:lockouts'
    roster_id           INTEGER REFERENCES roster (id),
    mode                TEXT    NOT NULL CHECK (mode IN ('direct', 'propose', 'deny')),
    granted_by          INTEGER REFERENCES app_user (id),
    granted_at          INTEGER NOT NULL
);

CREATE UNIQUE INDEX ux_plugin_grant
    ON plugin_grant (plugin_id, capability, COALESCE(roster_id, 0));

-- Configuración global (roster_id NULL) y overrides por roster.
CREATE TABLE plugin_config (
    id                  INTEGER PRIMARY KEY,
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    roster_id           INTEGER REFERENCES roster (id),
    enabled             INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    config_json         TEXT    NOT NULL DEFAULT '{}',
    updated_by          INTEGER REFERENCES app_user (id),
    updated_at          INTEGER NOT NULL
);

CREATE UNIQUE INDEX ux_plugin_config
    ON plugin_config (plugin_id, COALESCE(roster_id, 0));

-- Secretos cifrados (clave maestra fuera de la BD).
CREATE TABLE plugin_secret (
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    name                TEXT    NOT NULL,
    nonce               BLOB    NOT NULL,
    ciphertext          BLOB    NOT NULL,
    updated_at          INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, name)
);

-- Datos de un plugin colgados de una entidad. Legibles por todos los plugins salvo is_private = 1.
CREATE TABLE plugin_data (
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    entity_kind         TEXT    NOT NULL CHECK (entity_kind IN ('guild', 'character', 'roster', 'event')),
    entity_id           INTEGER NOT NULL,
    key                 TEXT    NOT NULL,
    data_json           TEXT    NOT NULL,
    is_private          INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    schema_version      INTEGER NOT NULL DEFAULT 1,
    updated_at          INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, entity_kind, entity_id, key)
);

CREATE INDEX ix_plugin_data_entity ON plugin_data (entity_kind, entity_id);

-- Almacén privado de cada plugin (nunca compartido).
CREATE TABLE plugin_kv (
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    key                 TEXT    NOT NULL,
    value               BLOB    NOT NULL,
    updated_at          INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, key)
);

CREATE TABLE plugin_schedule_run (
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    job                 TEXT    NOT NULL,
    last_run_at         INTEGER,
    last_status         TEXT    CHECK (last_status IN ('ok', 'error', 'timeout')),
    next_run_at         INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, job)
);

CREATE TABLE proposal (
    id                  INTEGER PRIMARY KEY,
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    action              TEXT    NOT NULL,                    -- p. ej. 'lineup.set_attendance'
    payload_json        TEXT    NOT NULL,
    reason              TEXT,
    scope_roster_id     INTEGER REFERENCES roster (id),      -- NULL = global
    status              TEXT    NOT NULL DEFAULT 'pending'
                                CHECK (status IN ('pending', 'accepted', 'rejected', 'expired', 'failed')),
    created_at          INTEGER NOT NULL,
    decided_by          INTEGER REFERENCES app_user (id),
    decided_at          INTEGER,
    result_json         TEXT,
    CHECK ((status = 'pending') = (decided_at IS NULL))
);

CREATE INDEX ix_proposal_pending ON proposal (scope_roster_id, created_at) WHERE status = 'pending';

------------------------------------------------------------------------------
-- Eventos del core y entrega a plugins (outbox)
------------------------------------------------------------------------------

CREATE TABLE outbox_event (
    id                  INTEGER PRIMARY KEY,
    uid                 TEXT    NOT NULL UNIQUE,             -- ULID; los plugins lo usan para ignorar duplicados
    kind                TEXT    NOT NULL,                    -- p. ej. 'signup.changed', 'plugin.bis.updated'
    payload_json        TEXT    NOT NULL,
    origin_plugin_id    TEXT    REFERENCES plugin (id),      -- un plugin no recibe sus propios eventos
    created_at          INTEGER NOT NULL
);

CREATE TABLE event_delivery (
    event_id            INTEGER NOT NULL REFERENCES outbox_event (id),
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    attempts            INTEGER NOT NULL DEFAULT 0,
    next_attempt_at     INTEGER NOT NULL,
    delivered_at        INTEGER,
    last_error          TEXT,
    PRIMARY KEY (event_id, plugin_id)
);

CREATE INDEX ix_delivery_pending ON event_delivery (next_attempt_at) WHERE delivered_at IS NULL;

------------------------------------------------------------------------------
-- Auditoría (append-only)
------------------------------------------------------------------------------

CREATE TABLE audit_log (
    id                  INTEGER PRIMARY KEY,
    at                  INTEGER NOT NULL,
    actor_kind          TEXT    NOT NULL CHECK (actor_kind IN ('user', 'plugin', 'system')),
    actor_user_id       INTEGER REFERENCES app_user (id),
    actor_is_developer  INTEGER NOT NULL DEFAULT 0 CHECK (actor_is_developer IN (0, 1)),
    actor_plugin_id     TEXT    REFERENCES plugin (id),
    view_as_user_id     INTEGER REFERENCES app_user (id),    -- inicio/fin de "ver como"
    action              TEXT    NOT NULL,                    -- p. ej. 'roster_member.add'
    entity_kind         TEXT,
    entity_id           TEXT,
    before_json         TEXT,
    after_json          TEXT,
    request_id          TEXT,
    CHECK ((actor_kind = 'user') = (actor_user_id IS NOT NULL)),
    CHECK ((actor_kind = 'plugin') = (actor_plugin_id IS NOT NULL))
);

CREATE INDEX ix_audit_entity ON audit_log (entity_kind, entity_id, at);
CREATE INDEX ix_audit_at ON audit_log (at);

CREATE TRIGGER audit_log_no_update BEFORE UPDATE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log es append-only');
END;

CREATE TRIGGER audit_log_no_delete BEFORE DELETE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log es append-only');
END;
