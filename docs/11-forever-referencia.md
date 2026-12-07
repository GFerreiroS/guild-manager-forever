# 11 · Referencia de WoW: Forever

Lo que se sabe a **7 de diciembre de 2026**, recopilado de fuentes públicas. Casi nada es oficial: comprueba antes de depender de un dato.

## El juego

- Classic+ de Blizzard: nivel 60, sin reinos. Se elige **región y ruleset** (Normal, PvP, Roleplay, Roleplay PvP).
- Los nombres de personaje y de hermandad son únicos en toda la región.
- Lanzamiento: 4 de noviembre de 2026.

## Raids

| Raid | Tamaño | Bosses | Apertura |
|---|---|---|---|
| Barrow Deeps | 10 | 8 | 9 dic 2026 |
| Hyjal Summit | 20 | 13 | 9 dic 2026 |
| Onyxia's Lair | 40 | 1 (requiere Drakefire Amulet) | 9 dic 2026 |

- Tamaños fijos, sin escalado flexible y una sola dificultad.
- **Reset semanal previsto** ("plan actual" según Blizzard). En Europa, la semana de ID va de miércoles a miércoles; el cambio es de madrugada (en torno a las 04:00 UTC).
- No se ha anunciado si Barrow Deeps y Hyjal comparten lockout.
- El tier 1 se reparte entre las tres raids.
- Roadmap anunciado: más raids en 2027 (de 10 y de 20 en primavera; una nueva y una "icónica" renovada en verano).

**Para el modelo:** periodo de reset y grupo de lockout configurables por instancia; precargar estas tres como datos editables.

## API web de Battle.net

Funciona con Forever, pero **Blizzard no la ha documentado**. Lo que sigue lo ha averiguado la comunidad.

### Namespaces y autenticación

- `static-forever-{región}`, `dynamic-forever-{región}`, `profile-forever-{región}`. Se puede fijar la versión estática (p. ej. `static-1.60.1_70399-forever-eu`).
- Regiones: US, EU, KR, TW (CN aparte).
- OAuth de siempre (develop.battle.net). Con token de aplicación (client credentials) basta para casi todo, incluidos los perfiles de personaje. El resumen de cuenta necesita token de usuario.

### Rulesets en lugar de reinos

- El índice de reinos da 404. Existen `/data/wow/ruleset/index` y `/data/wow/ruleset/{id}`.
- IDs en EU y US: 1 PvP, 2 Normal, 3 Roleplay, 15 Roleplay PvP.

### Personajes

- `GET /profile/wow/character/{nombre}-{apellido}?namespace=profile-forever-eu` (minúsculas, unidos por guion).
- Únicos por región con nombre + apellido. Con mayúsculas, espacios o solo el nombre: 404.
- Solo visibles desde **nivel 10** y tras hacer logout; antes, 404.
- El perfil trae `surname` y `ruleset` (no `realm`) y no trae `active_spec` (se saca de `/specializations` buscando el grupo activo).
- `/status` devuelve `{ id, is_valid }`: sirve para detectar pjs borrados y renombrados.
- Funcionan: equipment, achievements, appearance, collections, encounters (dungeons, raids), character-media, professions, pvp-summary, quests, reputations, specializations, statistics, titles.
- El resumen de cuenta puede ir 20-40 minutos por detrás del perfil; las imágenes, horas.

**Para el modelo:** clave estable = `id` del perfil; búsqueda por `(región, nombre, apellido)`; tolerar 404.

### Hermandad

- `GET /data/wow/guild/{slug}` (datos generales; trae facción, ruleset y número de miembros).
- `/roster`, `/activity`, `/achievements` en el namespace `profile`. Cada miembro del roster trae `surname` y `slug`.
- Comprobado con la API real el 07-12-2026 (`GET https://eu.api.blizzard.com/data/wow/guild/{slug}/roster?namespace=profile-forever-eu&locale=en_US`, token de aplicación): `members[]` con `rank` (0 = jefe) y `character` = `{ name, surname, id, level, playable_class: { id }, playable_race: { id }, faction: { type }, slug }`. El slug de la guild es el nombre en minúsculas (`ZugSur` → `zugsur`). Una guild de 282 miembros responde en una sola página.

### Huecos

- `journal-instance/index` vacío: la lista de instancias y bosses va en la configuración o en un plugin.
- Búsqueda de spells vacía; `/spell/{id}` y `/creature/{id}` dan 404.
- Alrededor del **43% de los items** consultados daban 404 en el endpoint de items de Forever.
- `encounters/raids` está sin comprobar con datos reales hasta que abran las raids.

### Usos posibles para el gestor

- Sincronizar miembros, rangos, clases y niveles (roster de la guild cada hora).
- Gear por slot (diario).
- Actividad: `last_login` y estadísticas, para avisar a los RL de quién lleva días sin jugar.
- Attunements: mirando `/quests/completed` y `/reputations` (por confirmar que salen ahí).

### Estado de los endpoints según wowdb.dev (revisado el 23-11-2026)

Fuente: https://wowdb.dev/forever-api (tabla de la comunidad, revisada cada semana; no hay documentación oficial).

| Estado | Cuántos | Cuáles (resumen) |
|---|---|---|
| Funcionan | 61 | Perfil de personaje y sus subrecursos, hermandad (`/data/wow/guild/{slug}` + `/roster`, `/activity`, `/achievements`), rulesets, items y medios, clases, razas, especializaciones, logros, subastas, etc. |
| Responden vacío | 6 | `journal-instance` (índice), heirlooms, búsquedas de spell, creature y realm |
| Dan 404 | 7 | `realm`, `connected-realm`, `token`, `pvp-season`, `spell/{id}`, `creature/{id}`, `pvp-bracket` |

Detalles útiles para los plugins:
- Namespaces `static-`, `dynamic-` y `profile-forever-{región}`; para personajes y hermandad, `profile-forever-{región}`.
- Basta un token de aplicación (client credentials) para perfiles y hermandad.
- Rulesets: 1 PvP, 2 Normal, 3 RP, 15 RP PvP (el formulario de la guild los ofrece).
- La ruta de subastas necesita la barra final (`.../auctions/`).
- `/profile/wow/character/{nombre-apellido}/achievements/statistics` devuelve contadores (útil para actividad).
- Monitor de la comunidad con el estado en vivo: https://api.ulminia.net

### Documentación de la comunidad

- wowdb.dev — The Forever API (tabla de endpoints y estado, revisada semanalmente): https://wowdb.dev/forever-api
- Notas de Pinta (namespaces, personajes, hermandades, preguntas abiertas): https://blizzard.pinta.land/forever/
- Hilo del foro "WoW: Forever API: what works so far, plus a TS client": https://us.forums.blizzard.com/en/blizzard/t/wow-forever-api-what-works-so-far-plus-a-ts-client/60334
- Librería TS con soporte de Forever: https://github.com/Pinta365/blizzard_api
- Pruebas endpoint por endpoint (5 nov): https://github.com/glholland/wowapi/pull/8
- Documentación oficial de Retail (rutas casi iguales; cambia el namespace): https://community.developer.battle.net/documentation/world-of-warcraft/game-data-apis

No hay crate de Rust con soporte de Forever: el plugin usará un cliente fino propio.

## Warcraft Logs

- Activo en `forever.warcraftlogs.com`; se pueden reclamar pjs de Forever conectando Battle.net.
- API GraphQL v2, en principio la misma (`/api/v2/client`, `/oauth`), pero la compatibilidad en Forever no está verificada.
- Los reports de Forever devolvían `gameVersion: 7`, sin zona ni particiones (puede cambiar al abrir las raids).
- WCL está cambiando su política de API (por la avalancha de herramientas generadas con IA); los proyectos comerciales necesitan permiso.
- Documentación de la API: https://www.archon.gg/wow/articles/help/api-documentation

## Sims

- SimulationCraft no soporta Forever y no se espera que Raidbots saque versión.
- MythicSim simula Forever con un motor propio open source: candidato para el plugin de sims (F4).

## API del juego (addons)

- Cliente 1.60.1. Los addons usan la API de **Mainline** (no la de Classic 1.12), **Lua 5.1** y `## Interface: 16001`.
- Comparte casi todas las APIs de la 12.1.5 y tiene el "desarme" de addons de Midnight: valores secretos, `COMBAT_LOG_EVENT_UNFILTERED` restringido, y mensajes entre addons bloqueados durante los encuentros.
- Fuera de instancias funcionan los mensajes de addon, la posición en el mapa, el roster de la guild, etc.
- Hay addons de calendario con TOC para Forever, lo que apunta a que `C_Calendar` existe (sin verificar a fondo).
- Ningún addon puede abrir conexiones de red: el único puente con el exterior son las SavedVariables (se escriben al hacer `/reload`, logout o desconectar).

Documentación de la comunidad:
- https://github.com/Thunderz96/forever-addon-kit
- https://github.com/xIGBClutchIx/ForeverPlusPlus/blob/main/docs/forever-api.md
- https://github.com/ericosg/wow-forever-addons/blob/main/kb/research/tooling-and-debugging.md
- https://wowforeverguides.com/addons/developers

## Otras fuentes de este documento

- Anuncio de raids (tamaños, attunement, reset semanal): https://www.icy-veins.com/wow-forever/news/weekly-reset-attunement-locations-raid-sizes-official-wow-forever-raid-preview/
- Bosses por raid y fecha de apertura: https://incendar.com/countdown_game_release_world_of_warcraft_forever_wow.php
- Hora del reset semanal por región: https://foreverstatus.com/server-time/
- Rulesets y unicidad de nombres: https://metaforge.app/wow-forever/server-status
- Roadmap de raids de 2027: https://blizzardwatch.com/2026/09/13/know-world-warcraft-forevers-new-zones-quests-dungeons-raids/
