---
name: raidmgr-invariantes
description: Reglas de dominio del Raid Manager de WoW Forever. Úsalo antes de tocar código, migraciones o tests de rosters, personajes, eventos, sign-ups, convocatoria, lockouts o permisos.
---

# Invariantes del dominio

Estas reglas no se negocian en el código. Si una tarea parece exigir romper alguna, para y pregunta al usuario antes de seguir. La versión larga está en `docs/02-dominio.md`; el porqué, en `docs/01-decisiones.md`.

## Personajes
1. Un pj se busca por `(región, nombre, apellido)` (`lookup_key` = `nombre-apellido` en minúsculas) y su clave estable es el `blizzard_id` del perfil cuando se conoce. Forever no tiene reinos.
2. Los pjs de menos de nivel 10, o sin logout desde que se crearon, dan 404 en la API: es normal, no un error. Se pueden dar de alta a mano.
3. `unclaimed` ⇔ sin usuario. Solo un pj **reclamado** puede apuntarse a eventos. Un pj sin reclamar sí puede estar en rosters y convocatorias.

## Rosters y pertenencias
4. Un personaje tiene como máximo **una pertenencia activa por tamaño de roster** (por defecto 10, 20 y 40; los tamaños se configuran).
   - BD: índice único parcial `(character_id, roster_size) WHERE left_at IS NULL` en `roster_member`, y FK compuesta `(roster_id, roster_size) -> roster(id, size)` para que el tamaño copiado no se desincronice.
5. Como máximo **un RL activo por roster**.
   - BD: índice único parcial `(roster_id) WHERE mgmt_role = 'leader' AND left_at IS NULL`.
   - Un roster sin RL es válido (puesto vacante) y debe generar un aviso al GM.
6. RL y oficial son cargos **del personaje dentro de una pertenencia**, nunca del usuario.
7. No hay titulares ni suplentes: todos son miembros. Quien convoca elige en cada raid.
8. Los roles posibles (tank/heal/dps) se guardan **por pertenencia**, al menos uno. El rol concreto de cada raid va en el sign-up y en la convocatoria.
9. Los mínimos de tanks y heals son configurables por roster y se comprueban al montar la convocatoria.
10. El tamaño de un roster con miembros no se cambia: se archiva y se crea otro.

## Eventos, sign-ups y convocatoria
11. Sign-up: `yes | no | late | tentative | bench`, rol obligatorio salvo con `no`, comentario opcional (≤ 500), uno por (evento, personaje).
12. Voluntario: pj que no es del roster y se ofrece (`kind = 'volunteer'`, nunca con `no`).
13. Pueden convocar: RL del roster, oficiales del roster, oficiales de guild, GM y desarrollador.
14. La convocatoria no supera el tamaño del roster.
15. Préstamo: pj que no es miembro del roster. Solo si **no tiene ningún boss muerto** de esa instancia, o de cualquier instancia de su `lockout_group`, en el periodo actual. Se comprueba al ofrecerse y al entrar en la convocatoria. Lo añade quien convoca; el prestado recibe aviso y puede rechazar.
16. Reset y lockout son **configurables por instancia** (`reset_period_days`, `reset_anchor_at`, `lockout_group`). Nunca hardcodees un día, una hora ni un periodo.
17. Las series generan eventos con antelación; una ocurrencia editada o cancelada no se regenera (`UNIQUE (series_id, occurrence_date)`).

## Tiempo
18. Guarda todo en UTC (ms Unix). Muestra en la zona IANA de la guild (`guild_settings.timezone`, la fija el GM). La hora local de una serie se convierte a UTC en la fecha de cada ocurrencia. Nunca uses offsets fijos como "UTC+1".

## Permisos
19. GM y oficiales de guild salen del rango en la guild, mapeado en `guild_rank`.
20. Desarrollador: rol **de usuario**, con todos los permisos. Solo se asigna en la configuración del servidor. Nunca asignable desde la web ni por plugins. Visible para el GM. Sus acciones quedan auditadas como tales.
21. "Ver como": solo lectura **forzada en el servidor** (rechaza toda escritura, no basta con ocultar botones). Solo hacia usuarios con permisos iguales o menores que los propios; el desarrollador puede ver como cualquiera. Lo usan desarrollador, GM y oficiales de guild. Queda auditado y los secretos siguen ocultos.
22. Los permisos se calculan en un único módulo y se comprueban en el servidor en cada petición.
23. Tener todos los permisos no permite saltarse estas invariantes.

## Historial y auditoría
24. Nada se borra: las bajas se cierran con `left_at`, `archived_at`, `withdrawn_at`, `removed_at` o un estado.
25. Toda escritura (usuario, plugin o sistema) deja una fila en `audit_log` con el antes y el después, en la misma transacción. `audit_log` es append-only (triggers).
26. Si un pj sale de la guild: se cierran sus pertenencias y se retiran sus sign-ups futuros; el historial queda.

## Al cambiar código
- Cada invariante con guardia en BD lleva además una validación en la capa de dominio (con un error legible) y un test.
- Si cambias la lógica de pertenencias, préstamos o convocatoria, añade o actualiza un test de propiedades (`proptest`).
- No relajes ni elimines una restricción de la base de datos sin aprobación explícita del usuario.
- Una migración ya aplicada no se edita: crea una nueva.
- Si una regla cambia con aprobación, actualiza este skill, `docs/02-dominio.md` y `docs/01-decisiones.md` en el mismo cambio.
