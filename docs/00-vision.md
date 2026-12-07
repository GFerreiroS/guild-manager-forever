# 00 · Visión

## Qué es

Un gestor de raids para una hermandad grande de **World of Warcraft: Forever**: rosters, eventos, sign-ups, convocatorias, préstamos entre rosters, permisos y auditoría. Todo lo que dependa de servicios externos (Blizzard, Warcraft Logs, Discord, BIS, sims, loot) entra por **plugins**.

## Para quién

- **La hermandad que lo creó:** más de 100 jugadores activos, unos 5 rosters de 20 y 2 de 40, y rosters de 10 desde que Forever tiene raids de ese tamaño.
- **Cualquier otra hermandad** que quiera hostearlo. Es mono-guild (una instalación = una hermandad), pero el código es libre (MIT) y hostearlo es trivial.
- **Desarrolladores de plugins**, propios y de terceros.

## Problemas que resuelve

- Mucha gente y pocos huecos: hay que saber quién puede ir, con qué rol, y elegir rápido.
- Varios rosters con horarios distintos (a las 13:00, a las 22:00…) y reglas de pertenencia claras.
- Préstamos entre rosters sin romper lockouts.
- Decisiones de los RL apoyadas en datos externos (gear, lockouts, sims) sin que nadie tenga que copiarlos a mano.

## Principios

1. **Velocidad.** Cada página responde al instante y el servidor cabe en una Raspberry Pi 4.
2. **Self-hosting trivial.** Un binario y un archivo de base de datos.
3. **No reimplementar.** APIs públicas y servicios de terceros, siempre detrás de un plugin.
4. **Core fino, plugins potentes.** El core sabe de rosters y raids; el resto, plugins.
5. **Los humanos deciden.** Los plugins pueden proponer cambios; el GM decide qué pueden hacer directamente.
6. **Transparencia.** Todo queda auditado. Hasta el rol de desarrollador es visible para el GM.
7. **Nada se pierde.** El historial se conserva siempre.

## Lo que no es

- No es multi-guild (no es un SaaS). Una instalación sirve a una hermandad.
- No es un sistema de loot. El loot irá como plugin.
- No es un simulador ni un calculador de BIS. Eso lo hacen servicios externos a través de plugins.
- No es una red social ni un foro. Para eso está Discord (integrado por plugin).
- No tiene zonas horarias por usuario. Hay una sola, la de la guild.

## Clientes

| Cliente | Estado |
|---|---|
| Web (htmx, sin SPA) | Fase 1 |
| Bot de Discord (como plugin) | Fase 2 |
| Addon del juego | Fase 3, **en pausa** hasta revisar el addon que ya usa la guild |
| App de escritorio (puente SavedVariables) | Fase 3, **en pausa** por lo mismo |

## Métrica de éxito

- Los RL montan una convocatoria en menos de un minuto.
- Nadie pregunta "¿a qué hora es la raid?" ni "¿estoy convocado?".
- Funciona en una Raspberry Pi 4 sin que nadie note lentitud.
- Un tercero puede escribir un plugin sin tocar el core.
