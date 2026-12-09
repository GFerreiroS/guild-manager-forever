-- Permisos configurables por rango de la guild y por cargo de roster (D-93).
-- Solo se guardan los cambios del GM: lo que no tiene fila sigue el valor por defecto del
-- rol al que está mapeado el rango (member / officer) o del cargo (RL / oficial de roster).
CREATE TABLE permission_override (
    subject     TEXT    NOT NULL CHECK (subject GLOB 'rank-[0-9]' OR subject IN ('roster-leader', 'roster-officer')),
    area        TEXT    NOT NULL,
    can_view    INTEGER NOT NULL CHECK (can_view IN (0, 1)),
    can_edit    INTEGER NOT NULL CHECK (can_edit IN (0, 1)),
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (subject, area)
);
