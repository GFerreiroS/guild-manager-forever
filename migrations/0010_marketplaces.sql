-- D-100: marketplaces de plugins (repositorios git con plugins ya compilados).
-- El oficial viene de config.toml ([marketplace].official) y no se puede quitar desde la web;
-- el GM puede añadir más. El core solo habla con git cuando el GM lo pide (D-101).

CREATE TABLE marketplace (
    id          INTEGER PRIMARY KEY,
    url         TEXT    NOT NULL UNIQUE CHECK (length(url) BETWEEN 1 AND 500),
    official    INTEGER NOT NULL DEFAULT 0 CHECK (official IN (0, 1)),
    -- Del marketplace.toml del repositorio, tras descargarlo.
    name        TEXT,
    description TEXT,
    added_by    INTEGER REFERENCES app_user (id),
    added_at    INTEGER NOT NULL,
    fetched_at  INTEGER,
    -- Último error al descargarlo (NULL si fue bien).
    fetch_error TEXT
);
CREATE UNIQUE INDEX marketplace_one_official ON marketplace (official) WHERE official = 1;
