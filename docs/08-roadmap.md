# 08 · Roadmap

| Fase | Contenido | Estado |
|---|---|---|
| **F1 · MVP** | Core completo + web + reclamar personajes | Hecha (10-12-2026). Falta probarla en una Raspberry Pi real |
| **F2** | Plugins Blizzard (Forever), Warcraft Logs y Discord | En curso: Battle.net y Resend hechos |
| **F3** | Addon del juego y app de escritorio | **En pausa** (revisar antes el addon que ya usa la guild) |
| **F4** | BIS, sims, loot y plugins de terceros | — (el marketplace se adelantó: D-100) |

## Definición de terminado (cada paso)

- El skill `raidmgr-verificar` pasa entero (fmt, clippy sin avisos, tests, `sqlx prepare --check`, `cargo deny`, y los plugins a `wasm32-wasip2`).
- Tests de lo nuevo, incluidas las reglas del dominio que toque.
- Textos por Fluent en los 7 idiomas (un test exige las mismas claves).
- Auditoría en toda escritura nueva.
- Documentación actualizada si cambió alguna decisión.

## F1 · Core (hecho)

Hecho entre el 07 y el 10-12-2026: dominio con sus reglas y tests, SQLite con auditoría y outbox, web completa (Askama + htmx + SSE), cuentas propias con aprobación y recuperación de contraseña, logins externos por plugin, "ver como", permisos por rango y por plugin, `/v1`, 7 idiomas, copia diaria, y la plataforma de plugins (host wasmtime, SDK, testkit, marketplace con instalar, actualizar y desinstalar sin reiniciar).

Queda, al final de todo:
- Probar la guía de `07-despliegue.md` en una Raspberry Pi 4 real y medir allí los objetivos de `04-arquitectura.md` (150 pjs, 7 rosters, 4 semanas de eventos).

## F2 · Plugins oficiales

1. **Blizzard Forever:** ~~"Entrar con Battle.net" (capacidad `identity`)~~ y ~~sincronización del roster de la guild (cada hora)~~ hechos el 07-12-2026; ~~reclamo automático tras el login~~ hecho el 10-12-2026 (D-104). Falta: perfiles y gear (diario, repartido), estadísticas (cada pocos días); tolerar 404 de pjs de nivel < 10.
2. **Warcraft Logs:** lockouts por boss desde `forever.warcraftlogs.com`, con badge "lockout" en la convocatoria (no marca ausencias). Pedir permiso a WCL si el uso lo requiere.
3. **Discord:** vinculación, avisos y comandos por interacciones HTTP.

## F3 · Addon y escritorio (en pausa)

Ver `12-addon-y-escritorio.md`. Primero: revisar el addon que ya usa la guild.

## F4

BIS (con otra fuente de datos de items), sims (si hay simulador que soporte Forever) y loot. Los terceros ya pueden publicar plugins en su propio marketplace (D-100).
