-- D-72 / D-104: personajes de la guild que una cuenta externa (p. ej. Battle.net) dice tener.
-- Los guarda el plugin de login (`identity.set-account-characters`) y el core los reclama para
-- el usuario que tenga esa cuenta vinculada, en cuanto esté activo (al entrar, al vincularla o
-- al aprobar su registro). Solo se reclaman pjs sin dueño.
CREATE TABLE identity_character (
    provider     TEXT    NOT NULL,
    account_id   TEXT    NOT NULL,
    character_id INTEGER NOT NULL REFERENCES game_character (id),
    seen_at      INTEGER NOT NULL,
    PRIMARY KEY (provider, account_id, character_id)
);
