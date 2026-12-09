-- D-87: retratos de los personajes. Los trae un plugin (p. ej. el de Battle.net, con
-- write:characters) y la web los sirve desde aquí: el navegador nunca llama a servicios externos.
-- avatar = cara cuadrada (listas, convocatoria); inset = retrato apaisado (ficha del pj).

CREATE TABLE character_portrait (
    character_id        INTEGER NOT NULL REFERENCES game_character (id),
    kind                TEXT    NOT NULL CHECK (kind IN ('avatar', 'inset')),
    mime                TEXT    NOT NULL CHECK (mime IN ('image/jpeg', 'image/png', 'image/webp')),
    data                BLOB    NOT NULL,
    sha256              TEXT    NOT NULL,
    updated_at          INTEGER NOT NULL,
    PRIMARY KEY (character_id, kind)
);
