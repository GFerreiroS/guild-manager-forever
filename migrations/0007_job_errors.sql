-- El último error de cada tarea programada de un plugin, para enseñarlo en su página
-- (antes solo quedaba "error" y había que mirar el log del servidor).
ALTER TABLE plugin_schedule_run ADD COLUMN last_error TEXT;
