-- 0003_local_accounts.sql · Cuentas propias del core y logins externos por plugin (D-71 revisada).
--
-- El core ya no depende de Battle.net: cada usuario tiene nombre y contraseña, y el registro
-- queda pendiente hasta que un oficial lo aprueba. Battle.net, Discord, etc. llegan como
-- plugins con la capacidad `identity` y se vinculan a una cuenta (`user_identity`).
--
-- Las columnas `bnet_account_id`, `battletag` y `discord_user_id` de `app_user` quedan sin uso
-- (SQLite no permite quitar columnas con UNIQUE); sus datos pasan a `username`.

------------------------------------------------------------------------------
-- Cuenta local
------------------------------------------------------------------------------

ALTER TABLE app_user ADD COLUMN username TEXT;                         -- como lo escribió
ALTER TABLE app_user ADD COLUMN username_key TEXT;                     -- en minúsculas, único
ALTER TABLE app_user ADD COLUMN password_hash TEXT;                    -- argon2id (PHC); NULL = solo login externo
ALTER TABLE app_user ADD COLUMN status TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending', 'active', 'rejected'));
ALTER TABLE app_user ADD COLUMN decided_at INTEGER;                    -- aprobación o rechazo

-- Los usuarios que ya existían (login con Battle.net) siguen activos, con su BattleTag como nombre.
UPDATE app_user
SET username     = COALESCE(battletag, 'usuario-' || id),
    username_key = lower(COALESCE(battletag, 'usuario-' || id)),
    status       = 'active'
WHERE anonymized_at IS NULL;

CREATE UNIQUE INDEX ux_user_username ON app_user (username_key);
CREATE INDEX ix_user_status ON app_user (status);

------------------------------------------------------------------------------
-- Cuentas externas vinculadas (una por proveedor y usuario)
------------------------------------------------------------------------------

CREATE TABLE user_identity (
    id                  INTEGER PRIMARY KEY,
    user_id             INTEGER NOT NULL REFERENCES app_user (id),
    provider            TEXT    NOT NULL,                  -- id del plugin, p. ej. 'raidmgr/blizzard-forever'
    account_id          TEXT    NOT NULL,                  -- id estable de la cuenta externa
    display_name        TEXT,                              -- p. ej. el BattleTag
    created_at          INTEGER NOT NULL,
    last_login_at       INTEGER,
    UNIQUE (provider, account_id),
    UNIQUE (user_id, provider)
);

-- Lo que había en bnet_account_id se conserva como identidad de Battle.net.
INSERT INTO user_identity (user_id, provider, account_id, display_name, created_at, last_login_at)
SELECT id, 'raidmgr/blizzard-forever', CAST(bnet_account_id AS TEXT), battletag, created_at, last_login_at
FROM app_user
WHERE bnet_account_id IS NOT NULL AND anonymized_at IS NULL;

------------------------------------------------------------------------------
-- Logins externos en curso (duran minutos; se borran al usarse o caducar)
------------------------------------------------------------------------------

-- El navegador lleva el `state` en una cookie y el plugin lo recibe en la URL; aquí solo se
-- guarda su SHA-256. Cuando el plugin confirma la cuenta, el host genera un token de un solo
-- uso para `/auth/external/finish` (también solo su hash).
CREATE TABLE external_login (
    state_hash          TEXT    PRIMARY KEY,
    provider            TEXT    NOT NULL,
    link_user_id        INTEGER REFERENCES app_user (id),  -- vincular a esta cuenta (si había sesión)
    created_at          INTEGER NOT NULL,
    expires_at          INTEGER NOT NULL,
    account_id          TEXT,
    display_name        TEXT,
    completed_at        INTEGER,
    finish_hash         TEXT    UNIQUE,
    CHECK ((completed_at IS NULL) = (account_id IS NULL))
);

CREATE INDEX ix_external_login_expires ON external_login (expires_at);
