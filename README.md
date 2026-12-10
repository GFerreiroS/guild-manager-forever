# Raid Manager · WoW Forever

Gestor de rosters, eventos y convocatorias de raid para una hermandad grande de **World of Warcraft: Forever**.
Self-hosted, rápido y pensado para correr en hardware mínimo (una Raspberry Pi 4 va sobrada).

> **Estado:** el core está terminado (diciembre de 2026), en 7 idiomas. F2 en curso: el plugin de Battle.net permite entrar con Battle.net, sincroniza el roster de la guild y reclama los personajes; el de Resend envía los correos. Los plugins oficiales están en [guild-manager-forever-plugins](https://github.com/GFerreiroS/guild-manager-forever-plugins) y se instalan desde el marketplace de la web. Ver `CLAUDE.md` → "Estado actual".
> "Raid Manager" y el prefijo `raidmgr` son nombres provisionales.

## Idea en una frase

Un **core fino en Rust** (rosters, eventos, convocatorias, permisos, auditoría) y **todo lo que habla con fuera es un plugin WASM**: Blizzard, Warcraft Logs, Discord, BIS, sims…

## Qué hace (MVP)

- Rosters con nombre de 10, 20 o 40. Un personaje puede estar como mucho en **un roster por tamaño**.
- Cada roster tiene un raid líder (RL) y oficiales. Todos son miembros: el RL elige quién entra en cada raid.
- Eventos con horario por roster (eventos recurrentes incluidos), sign-ups (sí / no / tarde / tentative / bench + comentario) y convocatoria con préstamos entre rosters.
- Permisos por rango de la guild, rol de desarrollador, "ver como" en solo lectura y auditoría de todo.
- Plataforma de plugins: permisos concedidos por el GM (directo o nada), UI declarativa.

## Stack

| Pieza | Elección |
|---|---|
| Core | Rust + Axum, un solo binario |
| Base de datos | SQLite (WAL), un solo archivo |
| Web | HTML del servidor con Askama + htmx + SSE (SortableJS y un `app.js` mínimo para lo interactivo), todo embebido en el binario |
| Plugins | WebAssembly Component Model con wasmtime; contrato en WIT |
| Plataformas | x86_64 y aarch64 (Raspberry Pi 4, VPS ARM) |
| Licencia | MIT |

## Cómo está organizado este repositorio

```
CLAUDE.md                  Instrucciones para Claude Code (léelo primero si usas agentes)
docs/                      Todo el diseño (ver índice abajo)
crates/                    El core: dominio, BD, host de plugins, web, servidor, SDK y testkit
plugins-examples/hola/     Plugin de ejemplo (tests de contrato)
wit/raidmgr-plugin.wit     Contrato de plugins (0.1)
migrations/                Esquema SQLite (migraciones)
locales/                   Textos en 7 idiomas (Fluent)
assets/                    CSS y JS de la web (embebidos en el binario)
config.example.toml        Configuración de ejemplo del servidor
.claude/skills/            Skills del proyecto para Claude Code
.github/workflows/ci.yml   CI: fmt, clippy, tests, sqlx, deny y binarios x86_64/aarch64
```

Los plugins oficiales están en otro repositorio: [guild-manager-forever-plugins](https://github.com/GFerreiroS/guild-manager-forever-plugins).

## Documentación

| Documento | Contenido |
|---|---|
| [00-vision](docs/00-vision.md) | Qué es, para quién, principios y lo que no es |
| [01-decisiones](docs/01-decisiones.md) | Registro de todas las decisiones con su motivo |
| [02-dominio](docs/02-dominio.md) | Glosario, reglas, permisos y flujos |
| [03-modelo-datos](docs/03-modelo-datos.md) | Tablas, restricciones e índices |
| [04-arquitectura](docs/04-arquitectura.md) | Crates, capas, flujos internos, seguridad, rendimiento y tests |
| [05-plugins](docs/05-plugins.md) | Contrato de plugins, manifiesto, ciclo de vida y marketplace |
| [06-web](docs/06-web.md) | Pantallas y reglas de la interfaz web |
| [07-despliegue](docs/07-despliegue.md) | Raspberry Pi 4, systemd, Cloudflare Tunnel, plugins, correo y copias |
| [08-roadmap](docs/08-roadmap.md) | Fases y lo que queda |
| [09-riesgos-y-preguntas](docs/09-riesgos-y-preguntas.md) | Riesgos conocidos y preguntas resueltas |
| [10-entorno](docs/10-entorno.md) | Preparar el entorno de desarrollo y Claude Code |
| [11-forever-referencia](docs/11-forever-referencia.md) | Lo que se sabe de WoW Forever (API, raids, addons) con fuentes |
| [12-addon-y-escritorio](docs/12-addon-y-escritorio.md) | Ideas para la Fase 3 (en pausa) |

## Empezar

1. Prepara el entorno: [docs/10-entorno.md](docs/10-entorno.md).
2. Lee [docs/00-vision.md](docs/00-vision.md), [docs/02-dominio.md](docs/02-dominio.md) y [docs/08-roadmap.md](docs/08-roadmap.md).
3. Para probarlo en local: copia `config.example.toml` a `config.toml`, pon tu nombre de usuario en `security.developers`, `cargo run -p raidmgr-server -- --config config.toml` y regístrate en `/register`.
4. Si trabajas con Claude Code, abre el proyecto en esta carpeta: `CLAUDE.md` y los skills de `.claude/skills/` se cargan solos.

## Licencia

MIT. Ver [LICENSE](LICENSE).
