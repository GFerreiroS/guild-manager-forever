# 09 · Riesgos y preguntas abiertas

## Riesgos

| # | Riesgo | Impacto | Mitigación |
|---|---|---|---|
| R1 | **La API de Blizzard para Forever no está documentada oficialmente.** Funciona (namespaces `*-forever-{región}`), pero todo lo sabe la comunidad probando y puede cambiar sin aviso. | Sincronización de guild, gear y reclamo automático | Todo detrás del plugin `blizzard-forever`; tratar los 404 como normales; alta y reclamo manuales siempre disponibles en el core. |
| R2 | **~43% de los items de Forever no tienen ficha en la API.** | Plugin de BIS | Otra fuente de datos de items (p. ej. los datos de Forever de Wowhead) en F4. |
| R3 | **SimulationCraft/Raidbots no soportan Forever.** | El plan de sims con Raidbots está bloqueado | Estudiar el motor de MythicSim (open source, simula Forever) en F4. Afecta también al optimizador de gear basado en SimC. |
| R4 | **Warcraft Logs:** la compatibilidad de la API v2 en `forever.warcraftlogs.com` no está verificada; WCL está cambiando su política de API y los proyectos comerciales necesitan permiso. Además, sin log no hay lockout. | Lockouts | Probarlo pronto en F2; pedir permiso si hace falta; el addon (F3) como segunda fuente; lockouts manuales siempre disponibles; sin log, responsabilidad del jugador (decidido). |
| R5 | **Lockouts de Forever:** el reset semanal es "plan actual" y no se sabe si Barrow Deeps y Hyjal comparten lockout. | Validación de préstamos | Periodo y grupo de lockout configurables por instancia. |
| R6 | **Pjs de menos de nivel 10, o sin logout desde que se crearon, son invisibles para la API.** | Sincronización | Alta manual; tolerar 404. |
| R7 | **Restricciones de addons en Forever** (API de Mainline con el "desarme" de Midnight: valores secretos, combate restringido, mensajes de addon bloqueados en encuentros). | F3 | El addon se usa sobre todo fuera de instancias. |
| R8 | **Addon de la guild desconocido.** | F3 | En pausa hasta revisarlo. |
| R9 | **Tarjeta SD de la Raspberry Pi.** | Corrupción de la base de datos | SSD por USB + Litestream. |
| R10 | **WASI/wasmtime cambian rápido** (WASI 0.3 acaba de salir). | Mantenimiento del host de plugins | Fijar la versión de wasmtime; HTTP saliente por interfaz propia; actualizar a propósito, no por arrastre. |
| R11 | **Alcance.** Cuatro clientes y muchos plugins. | El proyecto no sale nunca | Fases estrictas; el core está cerrado y cada integración es un plugin aparte. |
| R12 | **Discord y Battle.net exigen HTTPS público.** | Hostear en casa | Cloudflare Tunnel. |

## Preguntas resueltas

Todas se implementaron con la respuesta propuesta. Si alguna cambia, se apunta en `01-decisiones.md`.

| # | Pregunta | Respuesta |
|---|---|---|
| Q1 | Mínimos de tanks y heals sin cubrir: ¿bloquean publicar la convocatoria o solo avisan? | Solo avisan (el RL puede tener motivos) |
| Q2 | ¿Quién nombra al RL y quién a los oficiales del roster? | RL: oficiales de guild y GM. Oficiales del roster: el RL, oficiales de guild y GM. Configurable por rango (D-93) |
| Q3 | ¿Quién añade y quita miembros del roster? | RL, oficiales del roster, oficiales de guild y GM. Configurable (D-93) |
| Q4 | ¿Quién decide las propuestas de plugins? | No hay propuestas (D-86) |
| Q5 | ¿Quién aprueba los reclamos manuales y da de alta pjs a mano? | Oficiales de guild y GM |
| Q6 | ¿Puede el RL activar y configurar un plugin en su roster? | Sí (D-92) |
| Q7 | ¿Quién ve la auditoría? | Oficiales de guild y GM todo; el RL la de su roster |
| Q8 | ¿Reclamo automático con la cuenta de Battle.net? | Sí: el plugin `blizzard-forever` pasa los pjs y el core reclama (D-104) |
| Q9 | "Ver como": ¿solo hacia usuarios con permisos iguales o menores? | Sí (el desarrollador, a cualquiera) |
| Q10 | ¿Datos privados en `plugin-data`? | Sí, opcionales |
| Q11 | Nombre del proyecto | "Raid Manager" (`raidmgr`); el repositorio es `guild-manager-forever` |
| Q12 | ¿Estadísticas de asistencia? | Porcentaje por pj y roster en las últimas 4/8/12 semanas (D-90) |
| Q13 | Idioma fuente de los textos | Español, con inglés completo como reserva |
| Q14 | Retención del outbox entregado | 7 días |
| Q15 | ¿Momento de `event.starting_soon`? | 60 minutos antes, configurable |
