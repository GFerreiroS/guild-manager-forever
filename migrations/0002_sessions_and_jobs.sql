-- 0002_sessions_and_jobs.sql · Sesiones web y control de tareas en segundo plano.
--
-- 0001 no se edita (puede estar aplicada); lo que faltaba para la F1 va aquí.

------------------------------------------------------------------------------
-- Sesiones web
------------------------------------------------------------------------------

-- La cookie lleva un token aleatorio; aquí solo se guarda su SHA-256.
-- Las sesiones sí se borran (al salir o caducar): no son historial del dominio.
CREATE TABLE user_session (
    token_hash          TEXT    PRIMARY KEY,
    user_id             INTEGER NOT NULL REFERENCES app_user (id),
    created_at          INTEGER NOT NULL,
    expires_at          INTEGER NOT NULL,
    last_seen_at        INTEGER NOT NULL,
    view_as_user_id     INTEGER REFERENCES app_user (id),     -- "ver como" activo (solo lectura)
    CHECK (view_as_user_id IS NULL OR view_as_user_id <> user_id)
);

CREATE INDEX ix_session_user ON user_session (user_id);
CREATE INDEX ix_session_expires ON user_session (expires_at);

------------------------------------------------------------------------------
-- Eventos de raid: avisos emitidos una sola vez
------------------------------------------------------------------------------

ALTER TABLE raid_event ADD COLUMN starting_soon_sent_at INTEGER;
ALTER TABLE raid_event ADD COLUMN finished_sent_at INTEGER;

CREATE INDEX ix_event_status_start ON raid_event (status, starts_at);

------------------------------------------------------------------------------
-- Outbox: el repartidor crea las entregas por plugin suscrito
------------------------------------------------------------------------------

ALTER TABLE outbox_event ADD COLUMN dispatched_at INTEGER;

CREATE INDEX ix_outbox_pending ON outbox_event (id) WHERE dispatched_at IS NULL;

------------------------------------------------------------------------------
-- Logs de plugins (se muestran en su ficha; se recortan por antigüedad)
------------------------------------------------------------------------------

CREATE TABLE plugin_log (
    id                  INTEGER PRIMARY KEY,
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    at                  INTEGER NOT NULL,
    level               TEXT    NOT NULL CHECK (level IN ('trace', 'debug', 'info', 'warn', 'error')),
    message             TEXT    NOT NULL
);

CREATE INDEX ix_plugin_log ON plugin_log (plugin_id, at);
