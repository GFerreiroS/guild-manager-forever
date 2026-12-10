# CLAUDE.md · Raid Manager (WoW Forever)

Instrucciones para trabajar en este repositorio. Léelas enteras antes de tocar nada.

## Qué es

Gestor de rosters, eventos y convocatorias de raid para una hermandad grande de WoW: Forever (100+ activos, ~5 rosters de 20 y 2 de 40, también rosters de 10).
Mono-guild, pero cualquiera puede hostearlo. Objetivo de hardware: una Raspberry Pi 4.

**Arquitectura en una frase:** un core fino en Rust y todo lo que habla con servicios externos es un plugin WASM.

## Principios no negociables

1. **Velocidad ante todo.** Respuestas instantáneas y consumo mínimo. Cada dependencia nueva se justifica. Nada de frameworks de JS en el cliente.
2. **No reimplementar nada.** Se usan APIs públicas y servicios de terceros, siempre a través de plugins.
3. **El core no llama a servicios externos.** Las cuentas son propias (usuario y contraseña); Battle.net (también su login), Warcraft Logs, Discord, BIS y sims son plugins. Única excepción: el marketplace descarga catálogos de plugins con git, y solo cuando el GM lo pide (D-101).
4. **Las páginas nunca esperan a una API externa.** Los plugins guardan sus datos en el SQLite del core y la web solo lee de ahí.
5. **Las reglas del dominio se garantizan en la base de datos** siempre que se pueda, además de en el código.
6. **Nada se borra.** Las bajas se cierran con fecha o estado; el historial se conserva.
7. **Todo cambio queda auditado** (usuario, desarrollador, plugin o sistema).
8. **Self-hosting trivial:** un binario + un archivo `.db`. Sin Docker obligatorio, sin Redis, sin Postgres.
9. **Sencillo para el usuario medio** (gente de 40+ que no sabe mucho de internet). En las páginas que ve todo el mundo, solo lo que esa persona necesita para hacer su cosa: un botón y, como mucho, una frase corta de estado ("Sincronizando…", "Podrás volver a hacerlo en 4 minutos"). Nada de cifras internas, ids, nombres técnicos, errores de configuración ni instrucciones para el GM. Todo eso va a Administración (en plugins, al hueco `plugin-admin` de la página del plugin). Ante la duda, menos información (D-96).

## Stack

- Rust estable, edición 2024. Axum + Tokio.
- SQLite en modo WAL con `sqlx` (consultas comprobadas al compilar; modo offline con `.sqlx/` en el repo).
- Web: plantillas Askama compiladas, htmx 2.x, SSE para tiempo real, SortableJS y un `app.js` propio (sin Alpine, D-12). Todos los assets embebidos en el binario. Sin CDN.
- Plugins: WebAssembly Component Model, wasmtime, contrato en `wit/raidmgr-plugin.wit`. Los plugins oficiales se escriben en Rust (`wasm32-wasip2`).
- i18n con Fluent: es, en, de, fr, it, pt, ru.
- Zonas horarias con IANA (una sola, la de la guild). Internamente todo en UTC (milisegundos Unix).
- Licencia MIT. Dependencias con licencias compatibles (lo comprueba `cargo deny`).

## Estructura prevista del workspace

```
crates/
  raidmgr-domain/          Tipos y reglas puras. Sin IO, sin async, sin sqlx.
  raidmgr-db/              sqlx, migraciones embebidas, repositorios.
  raidmgr-plugin-host/     wasmtime, implementación del WIT, concesiones, outbox y entrega de eventos.
  raidmgr-web/             Axum: rutas, plantillas, SSE, auth, permisos, "ver como".
  raidmgr-server/          Binario: configuración, arranque, tareas en segundo plano.
  raidmgr-plugin-sdk/      Crate para autores de plugins (bindings del WIT + utilidades).
  raidmgr-plugin-testkit/  Host real sobre SQLite temporal para testear plugins sin el core.
plugins-examples/hola/     Plugin de ejemplo, usado en los tests de contrato.
                           Los plugins oficiales están en otro repositorio (guild-manager-forever-plugins, D-100).
wit/                       Contrato de plugins.
migrations/                Migraciones SQL (nunca se edita una ya aplicada).
locales/<idioma>/*.ftl     Textos de la interfaz.
assets/                    CSS, app.js y JS vendorizado (htmx, SortableJS).
```

Las dependencias solo fluyen hacia dentro: `server → web → db/plugin-host → domain`. `domain` no depende de nada del proyecto.

## Skills del proyecto (úsalos)

- `raidmgr-invariantes`: antes de tocar rosters, personajes, eventos, sign-ups, convocatoria o permisos.
- `raidmgr-contrato-plugins`: antes de tocar el WIT, el manifiesto, el host, los eventos, la UI declarativa o el SDK.
- `raidmgr-verificar`: **siempre** antes de decir que algo está terminado.

Recomendado además: el plugin Superpowers (método: plan → TDD → depuración sistemática → verificar). Ver `docs/10-entorno.md`.

## Comandos

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo nextest run --workspace          # o cargo test --workspace
cargo sqlx prepare --workspace --check # metadatos de consultas al día
cargo deny check
cargo build --target wasm32-wasip2 -p plugin-hola
cargo zigbuild --release --target aarch64-unknown-linux-gnu -p raidmgr-server
```

## Reglas de trabajo

- **Antes de cambiar una regla del dominio**, pregunta. Están en `docs/02-dominio.md` y en el skill `raidmgr-invariantes`.
- **Migraciones:** una ya aplicada no se edita; crea otra. SQL portable (evita lo que solo existe en SQLite cuando haya alternativa estándar), porque algún día podría añadirse Postgres.
- **Errores:** `thiserror` en las librerías, `anyhow` solo en el binario. Nada de `unwrap()` ni `expect()` en código de producción salvo invariantes demostrables, con comentario.
- **Logs:** `tracing`, con un `request_id` por petición.
- **Textos de la interfaz:** siempre por clave de Fluent, nunca escritos en la plantilla.
- **Fechas:** se guardan en UTC (ms Unix) y se muestran en la zona de la guild. Nunca offsets fijos.
- **Permisos:** se comprueban en el servidor, en un único módulo. Ocultar un botón no es seguridad.
- **"Ver como"** es de solo lectura y lo impone el servidor (rechaza cualquier escritura).
- **Secretos** (tokens, claves de plugins): cifrados en la base de datos y nunca en logs ni en la web.
- **Rendimiento:** objetivos en `docs/04-arquitectura.md`. Si un cambio los empeora, dilo.
- **Documentación:** si una decisión cambia, actualiza `docs/01-decisiones.md` y el documento afectado en el mismo cambio.
- **No toques** nada del addon ni de la app de escritorio: están en pausa (`docs/12-addon-y-escritorio.md`).

## Dónde está cada cosa

| Necesito… | Documento |
|---|---|
| Entender el producto | `docs/00-vision.md` |
| Saber por qué se decidió algo | `docs/01-decisiones.md` |
| Reglas, permisos, flujos | `docs/02-dominio.md` |
| Tablas y restricciones | `docs/03-modelo-datos.md`, `migrations/0001_init.sql` |
| Crates, seguridad, tests, rendimiento | `docs/04-arquitectura.md` |
| Plugins | `docs/05-plugins.md`, `wit/raidmgr-plugin.wit` |
| Pantallas | `docs/06-web.md` |
| Desplegar | `docs/07-despliegue.md` |
| Qué hacer ahora | `docs/08-roadmap.md` |
| Riesgos y dudas abiertas | `docs/09-riesgos-y-preguntas.md` |
| Datos de WoW Forever | `docs/11-forever-referencia.md` |

## Estado actual

Fase 1 implementada (diciembre de 2026): dominio, BD con auditoría y outbox, web completa (Askama + htmx + SSE), cuentas propias con registro y aprobación, logins externos por plugin (`identity`), "ver como", `/v1`, binario con tareas en segundo plano, host de plugins con wasmtime, SDK, testkit y `plugins-examples/hola` con tests de contrato. F2: plugin oficial `raidmgr/blizzard-forever` (login con Battle.net, reclamo automático de pjs y sincronización del roster). Recuperar la contraseña con el plugin `raidmgr/resend` (D-98) y copia diaria (D-99). Los plugins oficiales viven en el repositorio aparte `guild-manager-forever-plugins` y se instalan, actualizan y desinstalan desde la web, sin reiniciar (D-100, D-101, D-102; 10-12-2026). Retratos de pjs (D-87) y web rediseñada al estilo Apple. Pestaña Guild, respuesta en un toque desde Inicio, asistencia por roster, errores de tareas de plugins visibles, textos Fluent de plugins (D-91), configuración por roster (D-92), 7 idiomas y permisos configurables por rango (D-93) y por plugin (D-94) (09-12-2026).

Pendiente:
- Plugin `blizzard-forever` (F2): hechos el login con Battle.net (listo al activarlo, D-104), la sincronización del roster, los retratos y el reclamo automático; faltan perfiles y gear y estadísticas. Probar el login y el reclamo en un navegador con un cliente real (el resumen de cuenta de Forever no está comprobado).
- Comprobar `cargo zigbuild` para `aarch64` en local (lo hace la CI) y probar en una Raspberry Pi real.
- Revisar los textos de, fr, it, pt, ru con hablantes nativos.

Para probar en local: tu nombre en `security.developers`, `cargo run -p raidmgr-server -- --config config.toml` y regístrate en `/register`.
