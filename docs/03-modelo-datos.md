# 03 · Modelo de datos

El esquema completo y comentado está en [`migrations/0001_init.sql`](../migrations/0001_init.sql). Es un **borrador v0.1**: se ha comprobado que crea la base de datos y que las restricciones funcionan (ver "Comprobado"), pero se ajustará al implementar.

## Convenciones

| Qué | Cómo |
|---|---|
| Fechas y horas | `INTEGER`, milisegundos Unix en **UTC**, columnas `*_at` |
| Fechas locales de la guild | `TEXT 'YYYY-MM-DD'` (solo en series y ocurrencias) |
| Horas locales | `TEXT 'HH:MM'` en la zona de la guild |
| Booleanos | `INTEGER` 0/1 con `CHECK` |
| JSON | `TEXT`, columnas `*_json`, validado en la aplicación |
| Bajas | Nunca `DELETE`: `left_at`, `archived_at`, `withdrawn_at`, `removed_at` o un estado |
| Nombres | `game_character` y `raid_event` en vez de `character` y `event` (palabras reservadas o ambiguas en SQL) |

PRAGMAs por conexión: `foreign_keys = ON`, `busy_timeout = 5000`, `synchronous = NORMAL`. Al crear la base de datos: `journal_mode = WAL`.

## Tablas

### Guild

| Tabla | Para qué |
|---|---|
| `guild_settings` | Fila única: región, slug y nombre de la guild, ruleset, **zona horaria IANA**, idioma por defecto. |
| `guild_rank` | Mapeo de cada rango de la guild (0-9) a `gm`, `officer` o `member`. |
| `permission_override` | Cambios del GM sobre los permisos por defecto (D-93, migración 0008): `subject` (`rank-N`, `roster-leader`, `roster-officer`), `area` (un área de la web o `plugin:<id>`, D-94; en un plugin `can_edit` es «usar»), `can_view`, `can_edit`. Sin fila, vale el valor por defecto. |

### Usuarios y personajes

| Tabla | Para qué |
|---|---|
| `app_user` | La cuenta: `username` (único sin distinguir mayúsculas, vía `username_key`), `password_hash` (argon2id; NULL si solo entra con una cuenta externa), `status` (`pending` / `active` / `rejected`), idioma. `email` opcional (solo para recuperar la contraseña, único sin distinguir mayúsculas; migración 0009). `anonymized_at` para el borrado RGPD (la fila se conserva para que la auditoría siga siendo coherente; se borran nombre, contraseña y correo). Las columnas `bnet_account_id`, `battletag` y `discord_user_id` quedan sin uso desde la migración 0003. |
| `user_identity` | Cuentas externas vinculadas (D-77): proveedor (id del plugin), id de la cuenta externa, nombre visible. Única por `(proveedor, cuenta)` y por `(usuario, proveedor)`. |
| `password_reset` | Enlaces de un solo uso para poner una contraseña nueva (D-98): SHA-256 del token, usuario, quién lo creó (NULL si lo pidió el propio usuario por correo), caducidad (1 h por correo, 24 h si lo crea un oficial) y cuándo se usó. Crear uno anula los anteriores de esa persona; se borran a los 30 días. |
| `external_login` | Logins externos en curso (minutos): hash del `state`, proveedor, usuario a vincular, y, al completarse, la cuenta y el hash del token de un solo uso. Se borran al usarse o caducar. |
| `game_character` | El pj: región, nombre, apellido, `lookup_key` (`nombre-apellido` en minúsculas), `blizzard_id` (estable ante renombres), `addon_guid` (F3), clase, nivel, usuario, estado del reclamo, si sigue en la guild y su rango. |
| `character_portrait` | Retrato del pj por tipo (`avatar` o `inset`): MIME (`image/jpeg`, `image/png`, `image/webp`), bytes (≤ 256 KiB, comprobado en el dominio), SHA-256 y fecha. Clave `(character_id, kind)`. Lo escribe un plugin con `set-character-portrait` (D-87). |

Reglas en la base de datos:
- Único por `(region, lookup_key)` y por `blizzard_id`.
- `unclaimed` ⇔ sin usuario; `approved` ⇔ con método de reclamo (`bnet` u `officer`).
- `in_guild = 1` ⇔ sin `left_guild_at`.

### Rosters

| Tabla | Para qué |
|---|---|
| `roster` | Nombre único, tamaño, mínimos de tanks y heals, archivado. |
| `roster_member` | Pertenencia: roster, **copia del tamaño**, pj, cargo, roles posibles, alta, baja y motivo. |

Cómo se garantizan las reglas:

| Regla | Mecanismo |
|---|---|
| Un pj, una pertenencia activa por tamaño | Índice único parcial `(character_id, roster_size) WHERE left_at IS NULL` |
| El tamaño copiado no se desincroniza | FK compuesta `(roster_id, roster_size) → roster(id, size)` |
| Como máximo un RL activo | Índice único parcial `(roster_id) WHERE mgmt_role = 'leader' AND left_at IS NULL` |
| Un pj no está dos veces en el mismo roster | Índice único parcial `(roster_id, character_id) WHERE left_at IS NULL` |
| Al menos un rol posible | `CHECK (can_tank + can_heal + can_dps >= 1)` |
| Mínimos coherentes | `CHECK (min_tanks + min_heals <= size)` |

El tamaño de un roster con miembros no se cambia (la FK lo bloquea): se archiva y se crea otro.

### Instancias y lockouts

| Tabla | Para qué |
|---|---|
| `instance` | Raid: nombre, tamaño, `reset_period_days`, `reset_anchor_at` (un reset conocido), `lockout_group`. Se configura a mano porque el `journal-instance` de la API de Forever está vacío. |
| `boss` | Bosses de cada instancia, con orden. |
| `lockout_kill` | Un boss muerto por un pj en un periodo, según una fuente (`wcl`, `addon`, `blizzard`, `manual`). |

Cálculo del periodo actual: `period_start = anchor + floor((now - anchor) / period) * period` (en ms).
Un pj **tiene lockout** de una instancia si hay alguna fila en `lockout_kill` para un boss de esa instancia, o de cualquier instancia de su `lockout_group`, con el `period_start` actual.

### Eventos

| Tabla | Para qué |
|---|---|
| `event_series` | Recurrencia: roster, instancia, día ISO, hora local, duración, desde/hasta. |
| `raid_event` | Evento concreto: roster, serie y fecha de ocurrencia (si viene de una serie), instancia, inicio UTC, duración, estado, cuándo se publicó la convocatoria. |
| `signup` | Respuesta de un pj: tipo (`member` o `volunteer`), estado, rol, comentario. Clave `(event_id, character_id)`. |
| `lineup_slot` | Convocatoria: pj, rol, origen (`member`/`loan`), estado del préstamo, asistencia. `removed_at` en lugar de borrar. |

Generación de series: una tarea diaria crea los eventos de las próximas N semanas (`events.materialize_weeks`) con `ON CONFLICT DO NOTHING` sobre `(series_id, occurrence_date)`. Así, una ocurrencia editada o cancelada no se regenera. La hora local se convierte a UTC con la zona de la guild **en la fecha de cada ocurrencia** (los cambios de horario de verano se aplican solos).

Reglas que se comprueban en la aplicación (no se pueden expresar bien en SQL):
- La convocatoria no supera el tamaño del roster (contando lo no retirado).
- Los préstamos no tienen lockout de la instancia.
- Solo pjs reclamados se apuntan; los voluntarios no son miembros del roster.
- El rol del sign-up es uno de los roles posibles del pj en ese roster (para miembros).

### Notificaciones

`notification`: bandeja dentro de la web. El texto es una clave de Fluent con parámetros, así se muestra en el idioma de cada usuario.

### Plugins

| Tabla | Para qué |
|---|---|
| `plugin` | Instalado: id `editor/nombre`, versión, versión del contrato, hash, firma, manifiesto, origen (`manual` o `marketplace`), activado, fallos seguidos y `uninstalled_at` (D-102: la fila se queda porque la auditoría y el outbox la referencian; desinstalado no sale en ningún listado). |
| `marketplace` | Repositorios git de los que se instalan plugins (D-100, migración 0010): URL única, si es el oficial (como mucho uno, el de `config.toml`), nombre y descripción de su `marketplace.toml`, quién y cuándo lo añadió, última descarga y su error. |
| `plugin_grant` | Concesiones del GM: capacidad, ámbito (global o roster) y modo (`direct` o `deny`; `propose` desapareció en la migración 0005, D-86). |
| `plugin_config` | Configuración global y overrides por roster, y si está activo en ese ámbito. |
| `plugin_secret` | Secretos cifrados (nonce + texto cifrado). La clave maestra está fuera de la base de datos. |
| `plugin_data` | Datos del plugin colgados de una entidad. Legibles por todos los plugins salvo `is_private`. |
| `plugin_kv` | Almacén privado del plugin (tokens en caché, cursores…). |
| `plugin_schedule_run` | Última y próxima ejecución de cada tarea programada, su resultado y su último error (`last_error`, migración 0007, D-88). |
| ~~`proposal`~~ | Borrada en la migración 0005 (D-86): ya no hay propuestas. |

### Outbox

| Tabla | Para qué |
|---|---|
| `outbox_event` | Cada evento del core o de un plugin, con `uid` (ULID) y el plugin de origen. Se escribe **en la misma transacción** que el cambio que lo provoca. |
| `event_delivery` | Una fila por (evento, plugin suscrito): intentos, próximo intento con backoff, entregado, último error. |

### Auditoría

`audit_log`: append-only (dos triggers impiden `UPDATE` y `DELETE`). Quién (usuario, si es desarrollador, plugin o sistema), qué acción, sobre qué entidad, antes y después, `request_id`, y el usuario observado en las entradas de "ver como".

### Sesiones

Están en la migración `0002_sessions_and_jobs.sql` (tabla `user_session`, ver D-73), junto con las marcas de avisos enviados de `raid_event`, `outbox_event.dispatched_at` y `plugin_log`.

## Comprobado

Con SQLite y `foreign_keys = ON`, ejecutando `python3 scripts/check_schema.py migrations/0001_init.sql` (33 comprobaciones; en la F1 pasan a ser tests de Rust):
- La migración se aplica sin errores en una base de datos vacía.
- Se rechaza: un segundo roster activo del mismo tamaño para un pj, un segundo RL, un tamaño copiado que no coincide con el roster, un pj sin ningún rol posible, un sign-up sin rol (salvo "no"), un voluntario con "no", un préstamo sin estado, y cualquier `UPDATE`/`DELETE` en la auditoría.
- Se permite: el mismo pj en rosters de 10, 20 y 40 a la vez; volver a entrar en un roster de un tamaño tras darse de baja; un roster sin RL.

## Pendiente de decidir al implementar

- IDs públicos en URLs: ¿los enteros tal cual o un ID opaco? (Mono-guild y con permisos en servidor, los enteros bastan.)
- Retención de `outbox_event` y `event_delivery` entregados (por ejemplo, 30 días).
- Si la asistencia necesita un histórico propio para estadísticas o basta con `lineup_slot`.
