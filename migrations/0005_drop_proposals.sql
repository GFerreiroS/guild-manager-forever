-- D-86: fuera las propuestas de plugins. Cada escritura de un plugin se aplica ("directo") o se
-- deniega ("nada"); no hay bandeja que revisar. Las concesiones en "proponer" pasan a "nada".

UPDATE plugin_grant SET mode = 'deny' WHERE mode = 'propose';

CREATE TABLE plugin_grant_new (
    id                  INTEGER PRIMARY KEY,
    plugin_id           TEXT    NOT NULL REFERENCES plugin (id),
    capability          TEXT    NOT NULL,                    -- p. ej. 'read:characters', 'write:lockouts'
    roster_id           INTEGER REFERENCES roster (id),
    mode                TEXT    NOT NULL CHECK (mode IN ('direct', 'deny')),
    granted_by          INTEGER REFERENCES app_user (id),
    granted_at          INTEGER NOT NULL
);

INSERT INTO plugin_grant_new (id, plugin_id, capability, roster_id, mode, granted_by, granted_at)
SELECT id, plugin_id, capability, roster_id, mode, granted_by, granted_at FROM plugin_grant;

DROP TABLE plugin_grant;
ALTER TABLE plugin_grant_new RENAME TO plugin_grant;

CREATE UNIQUE INDEX ux_plugin_grant
    ON plugin_grant (plugin_id, capability, COALESCE(roster_id, 0));

DROP INDEX ix_proposal_pending;
DROP TABLE proposal;
