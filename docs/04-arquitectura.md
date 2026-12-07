# 04 · Arquitectura

## Vista general

```
           Navegador (htmx + SSE)        Clientes externos (/v1)      Plugins WASM
                    │                             │                       ▲
                    ▼                             ▼                       │ WIT
┌──────────────────────────────── raidmgr-server (un binario) ───────────┴──────────┐
│ raidmgr-web: rutas Axum, plantillas Askama, auth, permisos, ver como, SSE, /v1    │
│ raidmgr-plugin-host: wasmtime, implementación del WIT, concesiones, outbox        │
│ raidmgr-db: sqlx, migraciones, repositorios                                        │
│ raidmgr-domain: tipos y reglas puras                                               │
│ Tareas en segundo plano: series → eventos, entrega de eventos, tareas de plugins   │
└───────────────────────────────────────┬───────────────────────────────────────────┘
                                        ▼
                               SQLite (WAL) · un archivo
```

## Crates

| Crate | Responsabilidad | Depende de |
|---|---|---|
| `raidmgr-domain` | Tipos, reglas e invariantes. Funciones puras: "¿puede este pj entrar en este roster?", "¿tiene lockout?", "¿puede este usuario hacer X?". Sin IO, sin async. | — |
| `raidmgr-db` | Pool SQLite, PRAGMAs, migraciones embebidas, repositorios con `sqlx::query!`. Traduce errores de restricción a errores de dominio legibles. | domain |
| `raidmgr-plugin-host` | Carga, precompila y ejecuta plugins; implementa las interfaces del host del WIT; aplica concesiones y límites; entrega eventos del outbox; ejecuta tareas programadas. | domain, db |
| `raidmgr-web` | Rutas Axum (HTML y `/v1` JSON), plantillas, cuentas y logins externos, sesiones, permisos, "ver como", SSE, i18n. | domain, db, plugin-host |
| `raidmgr-server` | Binario: lee la configuración, abre la BD, aplica migraciones, arranca el servidor y las tareas. | todos |
| `raidmgr-plugin-sdk` | Para autores de plugins: bindings del WIT, tipos, utilidades, macro de registro. | (WIT) |
| `raidmgr-plugin-testkit` | Host real sobre una SQLite temporal para tests de plugins (D-35). | domain, db, plugin-host |

Regla: la lógica de negocio vive en `domain`. Los handlers de `web` solo validan la entrada, llaman a un servicio y renderizan.

## Flujo de una escritura

1. Llega la petición (formulario htmx o `/v1`). Se le asigna un `request_id`.
2. Se carga el contexto del usuario: pjs, cargos, rango en la guild, si es desarrollador, si está en "ver como".
3. **Si está en "ver como", se rechaza** cualquier método que no sea `GET`/`HEAD`.
4. Permisos: módulo único `permissions` en `domain`.
5. Validación de reglas en `domain` (con mensajes legibles).
6. Transacción en SQLite: cambio + fila de auditoría + eventos del outbox. **Todo o nada.**
7. Tras el commit: aviso a las conexiones SSE interesadas y despertar al repartidor del outbox.
8. Respuesta: fragmento HTML (htmx) o JSON (`/v1`).

## Escrituras de plugins

El plugin llama a una función de escritura del host. El host:
1. Comprueba la concesión (`direct`, `propose` o `deny`) para esa capacidad y ese ámbito.
2. `deny` → devuelve `denied`.
3. `propose` → crea una fila en `proposal` y devuelve `proposed(id)`. Cuando una persona la acepta, se ejecuta como una escritura normal, auditada con el plugin y la persona.
4. `direct` → ejecuta el mismo flujo que una escritura de usuario (validación de dominio, transacción, auditoría con `actor_kind = 'plugin'`) y devuelve `applied`.

## Tiempo real (SSE)

- Tras cada commit, la BD publica en un `tokio::sync::broadcast` qué cambió (`Change`): `event:<id>`, `roster:<id>`, `user:<id>` o una zona (`guild`, `characters`, `users`, `plugins`, `proposals`, `instances`, `audit`). Las zonas salen solas de la auditoría por el tipo de entidad; el almacén de un plugin avisa de `plugins` cuando escribe (no al pintar un panel, para no entrar en bucle).
- Cada pestaña abre **un** stream: `GET /live?path=<ruta>`. `routes/live.rs` traduce la ruta a los temas que esa página muestra (p. ej. `/rosters/3` → `roster:3`, cualquier evento, personajes, plugins, instancias; siempre el `user:<id>` propio para los avisos de la cabecera).
- El stream solo envía el nombre del tema, nunca datos. `assets/app.js` vuelve a pedir la página con la sesión y cambia el `<main>` y la cabecera. Así los permisos y el "ver como" se comprueban como en cualquier petición.
- No pisa al usuario: si está escribiendo (foco o formulario con cambios sin guardar), arrastrando o esperando una respuesta, espera. Mientras, las zonas marcadas `data-live-part` (la convocatoria de un evento) se refrescan por su cuenta.
- Sin estado en el cliente: al reconectar se refresca la página entera, por si se perdieron avisos.
- La navegación y los formularios van con `hx-boost`: nunca se recarga la página.

## Tareas en segundo plano

| Tarea | Frecuencia |
|---|---|
| Generar eventos de las series | Al arrancar y cada día |
| Repartir eventos del outbox a plugins | Continuo (despierta tras cada commit), con backoff exponencial por fallo |
| Tareas programadas de plugins | Según su manifiesto |
| Caducar propuestas antiguas | Cada hora |
| Avisar de rosters sin RL | Al quedar vacante y cada día |
| Limpieza de outbox entregado | Cada día |

Todas son tareas de Tokio en el mismo proceso. Nada de colas externas.

## Autenticación y sesiones

- **Cuentas propias** (D-71): nombre de usuario y contraseña con argon2id (en un hilo de bloqueo). Registro en `/register`, pendiente hasta que se aprueba en Administración → Cuentas nuevas. 10 fallos seguidos con un usuario lo bloquean 15 minutos (D-79). Cambiar la contraseña cierra las demás sesiones.
- **Logins externos por plugin** (D-77): `/auth/external/<plugin>` abre un intento (`external_login`), pone el `state` en la cookie `rm_ext` y manda al navegador a `/plugins/<plugin>/hook/login?state=…`. El plugin hace su OAuth (la URL pública de su hook le llega en la cabecera `x-raidmgr-hook-base`) y, en su hook de vuelta, llama a `identity.complete-login`, que devuelve `/auth/external/finish?token=…`. La web solo acepta ese token con la cookie del mismo navegador: si había sesión, vincula; si la cuenta ya estaba vinculada, entra; si no, crea un registro pendiente sin contraseña.
- *(Propuesta D-72, F2)* El plugin `blizzard-forever` reclamará los pjs del usuario con el resumen de cuenta de Forever tras su login.
- **Sesiones** en cookie (`HttpOnly`, `Secure`, `SameSite=Lax`) con store en SQLite. Solo las cuentas activas tienen sesión válida.
- **Desarrolladores** (D-78): la lista de nombres de usuario de la configuración se lee al arrancar.
- **El core no hace HTTP saliente.** Battle.net, Discord, etc. son plugins.

## Seguridad

- Permisos siempre en el servidor, en un único módulo, con tests por cada fila de la matriz de `02-dominio.md`.
- CSRF: `SameSite=Lax` + comprobación de `Origin` en todo lo que no sea `GET`.
- Cabeceras: `Content-Security-Policy` estricta (sin scripts en línea; todos los JS son archivos propios), `X-Content-Type-Options`, `Referrer-Policy`.
- Plantillas con escape automático. Los plugins nunca inyectan HTML (UI declarativa).
- Secretos de plugins cifrados con XChaCha20-Poly1305. La clave maestra va en una variable de entorno (`RAIDMGR_SECRET_KEY`), nunca en la BD ni en el repo.
- Plugins aislados: sin acceso a archivos, red solo hacia los dominios de su manifiesto, límites de tiempo y memoria.
- Logs sin tokens ni secretos.

## Internacionalización

- Fluent (`.ftl`) en `locales/<idioma>/`. Idiomas: es, en, de, fr, it, pt, ru.
- Idioma: el del usuario → el por defecto de la guild → inglés.
- Nombres del juego (clases, instancias, bosses) en el idioma correspondiente cuando un plugin los aporte; si no, el nombre configurado.
- Fechas formateadas según el idioma, siempre en la zona de la guild.

## Rendimiento

Objetivos para una Raspberry Pi 4 (4 GB, SSD por USB) con datos de una guild de ~150 personajes:

| Métrica | Objetivo |
|---|---|
| Tiempo de servidor de una página (p95) | < 20 ms |
| Escritura con auditoría y outbox (p95) | < 10 ms |
| RAM en reposo | < 60 MB (sin contar plugins) |
| RAM por plugin cargado | < 16 MB típico, 64 MB máximo configurable |
| Binario | < 30 MB |
| Peso de una página (HTML + CSS + JS, sin caché) | < 100 KB |
| Arranque en frío | < 1 s con plugins ya precompilados |

Cómo:
- Plantillas compiladas (Askama) y assets embebidos con caché larga y hash en el nombre.
- Consultas preparadas y comprobadas al compilar; índices en todas las búsquedas frecuentes.
- Pool de conexiones de lectura + una conexión de escritura (SQLite permite un solo escritor).
- Compresión (gzip/brotli) con `tower-http`.
- Plugins precompilados (caché de wasmtime) y con instancias preparadas (`InstancePre`).

## Calidad y tests

| Nivel | Qué | Herramienta |
|---|---|---|
| Dominio | Reglas e invariantes; tests de propiedades para pertenencias, préstamos y convocatoria | `cargo test`, `proptest` |
| Base de datos | Cada restricción de la migración rechaza lo que debe; repositorios | SQLite en archivo temporal |
| Permisos | Una prueba por cada fila de la matriz de permisos | tests de `domain` |
| HTTP | Handlers con `tower::ServiceExt::oneshot`; "ver como" rechaza escrituras | tests de `web` |
| Plugins | Contrato: el plugin de ejemplo compilado a `wasm32-wasip2` contra el host real | tests de `plugin-host` |
| Rendimiento | Humo: tiempos de las páginas principales con datos de prueba | `oha` o un test con `criterion` |

Definición de terminado: el skill `raidmgr-verificar` pasa entero.

## Dependencias previstas

Orientativas; fija versiones al crear el workspace y compruébalas con `cargo deny`.

| Necesidad | Crate |
|---|---|
| HTTP | `axum`, `tokio`, `tower`, `tower-http` (compresión, trazas, cabeceras) |
| Plantillas | `askama` (con su integración para Axum) |
| Base de datos | `sqlx` (features: `sqlite`, `runtime-tokio`, `macros`, `migrate`) |
| Zonas horarias | `jiff` (IANA, horario de verano) |
| Serialización | `serde`, `serde_json`, `toml` |
| Errores | `thiserror` (librerías), `anyhow` (binario) |
| Trazas | `tracing`, `tracing-subscriber` |
| Contraseñas | `argon2` (argon2id) |
| HTTP saliente (solo el host de plugins) | `reqwest` (rustls) |
| Sesiones | Tabla propia `user_session` (D-73) |
| i18n | `fluent-templates` o `fluent-bundle` |
| Assets embebidos | `rust-embed` |
| Cifrado | `chacha20poly1305` |
| IDs de eventos | `ulid` |
| Plugins | `wasmtime` (component model), `wit-bindgen` (SDK) |
| Tests | `proptest`, `tempfile` |
