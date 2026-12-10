-- D-102: desinstalar plugins desde la web. La fila del plugin se queda (la auditoría y el
-- outbox la referencian) marcada como desinstalada; sus concesiones, tareas y entregas
-- pendientes se borran. Sus datos, configuración y secretos se quedan salvo que el GM pida
-- borrarlos. Reinstalarlo empieza de cero: desactivado, lecturas sí y escrituras en "nada".
ALTER TABLE plugin ADD COLUMN uninstalled_at INTEGER;
