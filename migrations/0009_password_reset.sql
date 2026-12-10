-- D-98: correo opcional para recuperar la contraseña y enlaces de un solo uso para cambiarla.
-- El correo lo envía un plugin con la capacidad `write:email` (p. ej. raidmgr/resend); el core
-- no llama a servicios externos. En la BD solo va el SHA-256 del enlace.

ALTER TABLE app_user ADD COLUMN email TEXT
    CHECK (email IS NULL OR (length(email) BETWEEN 3 AND 254 AND email LIKE '%_@_%'));
CREATE UNIQUE INDEX app_user_email ON app_user (lower(email)) WHERE email IS NOT NULL;

CREATE TABLE password_reset (
    token_hash  TEXT    PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES app_user (id),
    -- Quién lo creó: NULL si lo pidió el propio usuario por correo; si no, el oficial.
    created_by  INTEGER REFERENCES app_user (id),
    created_at  INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL CHECK (expires_at > created_at),
    used_at     INTEGER
);
CREATE INDEX password_reset_user ON password_reset (user_id);
