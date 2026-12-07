-- D-85: las sincronizaciones (guild-sync, characters) y la identidad solo admiten "directo" o
-- "nada". Las concesiones en "proponer" pasan a "nada" (el GM decide si las activa) y las
-- propuestas pendientes de sincronizaciones caducan: aceptarlas ahora aplicaría datos viejos, y
-- la próxima sincronización trae el estado actual.

UPDATE plugin_grant
SET mode = 'deny'
WHERE mode = 'propose'
  AND capability IN ('write:guild-sync', 'write:characters', 'write:identity');

UPDATE proposal
SET status = 'expired',
    decided_at = CAST(strftime('%s', 'now') AS INTEGER) * 1000
WHERE status = 'pending'
  AND action IN ('sync-guild-member', 'mark-left-guild', 'update-character-profile');
