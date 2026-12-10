# 05 · Plugins

Todo lo que habla con servicios externos es un plugin: Blizzard, Warcraft Logs, Discord, BIS, sims, loot… Los escriben el responsable del proyecto y terceros.

- Contrato: [`wit/raidmgr-plugin.wit`](../wit/raidmgr-plugin.wit) (borrador v0.1, validado con `wasm-tools`).
- Manifiesto de ejemplo: [`docs/ejemplos/plugin.toml`](ejemplos/plugin.toml).
- Reglas para quien toque el contrato: skill `raidmgr-contrato-plugins`.

## Tecnología

- **WebAssembly Component Model**, ejecutado con **wasmtime** dentro del proceso del core.
- Plugins oficiales en **Rust**, compilados a `wasm32-wasip2` (el compilador de Rust produce componentes directamente para ese target).
- Otros lenguajes pueden compilar al mismo contrato (por ejemplo, Python con `componentize-py`, JS con `jco`), aunque no son prioridad.
- WASI 0.3 (async nativo en el Component Model) salió en junio de 2026. Se empieza con WASI 0.2 (`wasm32-wasip2`), que es lo maduro en Rust, y se migrará cuando el soporte de Rust para 0.3 esté estable.

Por qué WASM y no procesos externos: rendimiento casi nativo, sin contenedores por plugin (cabe en una Raspberry Pi), aislamiento real y permisos por capacidad.

## Anatomía de un plugin

```
plugins/raidmgr__warcraftlogs/
  plugin.toml          Manifiesto
  warcraftlogs.wasm    Componente
  schemas/*.json       Esquemas de configuración y de datos
  locales/<idioma>/    Textos Fluent del plugin
```

### Manifiesto (`plugin.toml`)

| Sección | Contenido |
|---|---|
| `[plugin]` | `id` (`editor/nombre`), nombre, versión, `api` (versión del contrato), descripción, licencia, autores, archivo `.wasm` |
| `[permissions]` | `read`, `write` (capacidades) y `network` (dominios permitidos) |
| `[events]` | Eventos a los que se suscribe |
| `[[schedule]]` | Tareas programadas (`job`, `every`) |
| `[secrets]` | Nombres de los secretos que necesita |
| `[config]` | Esquema JSON de su configuración (la web genera el formulario) |
| `[data.<entidad>.<clave>]` | Esquema de los datos que publica y si son privados |
| `[ui]` | Huecos de la web donde muestra paneles |
| `[i18n]` | Carpeta de textos |
| `[exports]` | Funciones que ofrece a otros plugins |
| `[dependencies]` | Otros plugins de los que depende, con versión |

### Capacidades (v0.1)

| Lectura | Escritura |
|---|---|
| `guild`, `characters`, `rosters`, `instances`, `events`, `signups`, `lineup`, `lockouts` | `guild-sync`, `characters`, `lockouts`, `signups`, `attendance`, `notifications`, `identity` |

Cada capacidad de escritura se concede en un modo: **directo** (se aplica) o **nada** (se deniega). No hay propuestas (D-86). Al instalar un plugin, sus escrituras empiezan en **nada** y el GM las activa a mano, salvo `identity`, que empieza en **directo** (D-104): un plugin de login sirve en cuanto el GM lo activa y le pone los secretos. La concesión puede ser global o por roster. Toda escritura aplicada queda auditada con el plugin como actor.

## Lo que exporta un plugin (`handler`)

| Función | Cuándo la llama el core |
|---|---|
| `init(config)` | Al cargar y al cambiar la configuración |
| `on-event(evento)` | Por cada evento al que esté suscrito |
| `on-schedule(job)` | Según sus tareas programadas |
| `on-http(petición)` | Webhooks entrantes en `/plugins/<id>/hook/...` (p. ej. interacciones de Discord o la vuelta de un OAuth). `url` lleva la ruta y la query; la cabecera `x-raidmgr-hook-base` trae la URL pública del hook (la pone el host) |
| `render-panel(contexto)` | Al pintar un hueco de la web donde el plugin tiene panel |
| `on-action(id, payload, usuario)` | Clic en un botón de su panel |
| `call(función, args)` | Otro plugin le llama (plugins-framework) |

## Lo que le da el core (imports)

| Interfaz | Para qué |
|---|---|
| `domain-read` | Leer guild, personajes, rosters, instancias, eventos, sign-ups, convocatoria, lockouts |
| `domain-write` | Escribir con las mismas reglas y auditoría que un usuario; devuelve `applied` o `denied` |
| `plugin-data` | Sus datos colgados de entidades; leer los públicos de otros plugins |
| `kv` | Almacén privado |
| `secrets` | Secretos configurados por el GM |
| `outbound-http` | HTTP saliente, solo a los dominios del manifiesto |
| `events` | Emitir eventos propios (`plugin.<id>.<nombre>`) |
| `plugins` | Llamar a funciones de otros plugins |
| `identity` | Confirmar un login externo (`complete-login(state, cuenta)`) y decir qué pjs tiene esa cuenta (`set-account-characters(cuenta, ids de Blizzard)`, D-104: los de la guild se reclaman solos para su usuario). El botón de entrar sale solo si el plugin está activado, `identity` en directo y todos sus secretos puestos. Ver D-77 y `04-arquitectura.md` → Autenticación |
| `logging` | Logs (aparecen en la ficha del plugin) |

**HTTP saliente por una interfaz propia del host** (y no `wasi:http` directo): el host aplica la lista de dominios, el timeout y el tamaño máximo, y el contrato es síncrono y sencillo.

## Eventos del core (v0.1)

| Evento | Payload (resumen) |
|---|---|
| `character.created`, `character.claimed`, `character.left_guild` | `character_id` |
| `roster.created`, `roster.updated`, `roster.archived` | `roster_id` |
| `roster.leader_vacant` | `roster_id` |
| `roster_member.joined`, `roster_member.left`, `roster_member.role_changed` | `roster_id`, `character_id` |
| `event.created`, `event.updated`, `event.cancelled` | `event_id` |
| `event.starting_soon` | `event_id`, minutos que faltan |
| `event.finished` | `event_id` |
| `signup.changed` | `event_id`, `character_id`, estado |
| `lineup.changed`, `lineup.published` | `event_id` |
| `loan.requested`, `loan.answered` | `event_id`, `character_id`, respuesta |
| `lockout.recorded` | `character_id`, `boss_id` |
| `notification.created` | `user_id`, `kind` (para que Discord u otros la reenvíen) |
| `plugin.<id>.<nombre>` | Lo que defina el plugin |

Garantías:
- **Al menos una vez**: si el plugin falla, se reintenta con backoff. Usa `uid` para ignorar duplicados.
- **Un plugin no recibe sus propios eventos** (evita bucles).
- El evento se crea en la misma transacción que el cambio: nunca hay eventos de cambios que no ocurrieron.

## UI declarativa

El plugin devuelve un `panel` con componentes: `heading`, `text`, `pairs` (clave-valor), `badge`, `table`, `link` (solo http/https) y `button` (con confirmación opcional). El core lo pinta con sus propias plantillas. Un plugin **nunca** envía HTML ni scripts.

Huecos: página de la guild, ficha de personaje, roster, evento, fila de la convocatoria (para badges como "lockout" o "sim de hace 3 días"), `plugin-admin`, la página del plugin en Administración → Plugins (solo GM, `entity-id` 0), y `guild-actions`, botones en la cabecera de la pestaña Guild (D-97).

Los botones llevan estado: `ready`, `busy` (flechas girando) o `wait(segundos)` (desactivado con cuenta atrás debajo). Los paneles se pintan con una segunda instancia del plugin, para que una página nunca espere a una tarea larga; por eso el estado del plugin va en `kv` o en sus datos, nunca en variables en memoria.

Los huecos que ve todo el mundo tienen que ser sencillos: un botón y, como mucho, una frase corta de estado. El detalle técnico (cifras, errores, configuración) va en `plugin-admin` (D-96).

En el futuro, el addon (F3) podría pintar estos mismos paneles.

## Datos y plugins-framework

- `plugin-data` de un plugin es **legible por todos los plugins** sin pedir permiso, salvo lo que su dueño marque como privado.
- El almacén privado (`kv`) y los secretos **nunca** se comparten.
- **Solo el dueño escribe** en sus datos. Para que otro plugin cambie algo, llama a una función que el dueño exporta.
- Un plugin puede ser un framework para otros (por ejemplo, un "BIS framework" que usan varios plugins de BIS por fuente).

## Límites y estabilidad

| Límite | Por defecto (configurable) |
|---|---|
| Tiempo por llamada interactiva (`render-panel`, `on-action`, `on-http`) | 2 s |
| Tiempo por tarea (`on-event`, `on-schedule`) | 30 s |
| Memoria por instancia | 64 MB |
| Respuesta HTTP saliente | 10 MB |
| Fallos seguidos antes de desactivar | 5 (avisa al GM) |

Los `.wasm` se precompilan al instalar (caché de wasmtime) para arrancar al instante.

## Ciclo de vida

1. **Instalar.** Desde Administración → Plugins → Marketplace (D-100): se carga sin reiniciar. También vale copiar la carpeta del plugin en `plugins/<editor>__<nombre>/` y reiniciar.
2. **Revisar permisos.** El GM (o el desarrollador) ve lo que pide el manifiesto y concede cada capacidad en un modo.
3. **Configurar.** Formulario generado del esquema; secretos aparte. Configuración global y overrides por roster.
4. **Activar.** Global o por roster.
5. **Funcionar.** Eventos, tareas, paneles. Su ficha muestra estado, últimos errores y logs.
6. **Actualizar.** Desde el marketplace («Actualizar», si cambia la versión o el `.wasm`). Si la nueva versión pide permisos nuevos, empiezan denegados hasta que el GM los apruebe (la página del marketplace los avisa antes).
7. **Desactivar o desinstalar.** «Desinstalar» en su página (D-102): sin reiniciar; se retiran sus concesiones y tareas. Sus datos, configuración y secretos se conservan salvo que el GM marque borrarlos. Al reinstalarlo empieza de cero (desactivado, escrituras en «nada»).

## Marketplace (D-100, D-101)

Un marketplace es un repositorio git con plugins ya compilados:

```text
marketplace.toml                 [marketplace] name = "…", description = "…"
dist/<editor>__<nombre>/         plugin.toml + el .wasm + locales/ (opcional)
```

- El **oficial** es https://github.com/GFerreiroS/guild-manager-forever-plugins (`[marketplace] official` en `config.toml`; no se quita desde la web). El GM puede añadir otros con su URL (https://, ssh:// o `git@host:ruta`, sin credenciales en la URL).
- Solo el GM (y el desarrollador) los gestiona, en Administración → Plugins → Marketplace.
- El core solo llama a git cuando el GM añade uno o pulsa «Actualizar catálogo» (`git clone --depth 1` en `data/marketplaces/<id>`, sin terminal, hooks, submódulos ni enlaces simbólicos, con límite de tiempo). La página solo lee la copia local.
- «Instalar» y «Actualizar» comprueban que el componente compila y encaja con el contrato, copian la carpeta a `plugins/` y la cargan sin reiniciar. El hash del `.wasm` queda en la BD; lo instalado empieza desactivado y sin escrituras.
- Auditoría: `marketplace.add`, `marketplace.remove`, `marketplace.official`, `plugin.install`, `plugin.update`, `plugin.uninstall`.
- Desinstalar: en la página de cada plugin (D-102).
- Sin firma de plugins (D-103): la confianza la pone el GM al elegir qué repositorios añade.

Para publicar una versión de un plugin del repositorio oficial: cambia `version` en su `plugin.toml`, ejecuta `scripts/build-dist.sh` (compila y rellena `dist/`) y haz commit de `dist/`.

## Versionado del contrato

- Paquete `raidmgr:plugin@0.1`, sin versionado formal (D-103). Lo que se añade no rompe los componentes ya compilados; un cambio que rompa se hace recompilando los plugins del repositorio oficial, sin periodo de transición.
- Cada cambio actualiza a la vez el WIT, el host, el SDK, el testkit y los tests de contrato.

### Cambios del contrato

| Fecha | Versión | Tipo | Cambio |
|---|---|---|---|
| 10-12-2026 | 0.1 | Añadido | `identity.set-account-characters(account-id, character-ids: list<s64>) -> result<u32>`: el plugin de login dice qué pjs (ids de Blizzard) tiene la cuenta; el host guarda la lista y reclama los de la guild para el usuario de esa cuenta, ahora o cuando entre o lo aprueben; devuelve cuántos reclamó (D-104). `write:identity` empieza en directo. Los componentes compilados antes siguen cargando. |
| 10-12-2026 | 0.1 (borrador) | Añadido | Capacidad `write:email` (solo directo o nada): el core le pasa correos para enviar llamando a su función exportada `send-email` con `{"to","subject","text","html"}` (D-98). Sin cambios en el WIT; los componentes compilados antes siguen cargando. |
| 10-12-2026 | 0.1 (borrador) | Rotura | Nuevo hueco `guild-actions` (cabecera de la pestaña Guild; solo se pintan los botones) y campo `state: button-state` en `action-button` (`ready`, `busy`, `wait(u32)` segundos, con tope de un día) (D-97). Los componentes compilados antes no cargan: se recompilan los de este repositorio. El host pinta los paneles con una segunda instancia del plugin; un plugin debe guardar su estado en `kv` o en sus datos, no en memoria. |
| 10-12-2026 | 0.1 (borrador) | Rotura | Nuevo hueco `plugin-admin` en `enum slot` (la página del plugin en Administración → Plugins, `entity-id` 0, D-96). Añadir un caso a un enum cambia el tipo de `render-panel`, así que los componentes compilados antes no cargan: se recompilan los de este repositorio. Sin subir la versión porque el contrato sigue en borrador. |
| 09-12-2026 | 0.1 (borrador) | Añadido | Interfaz `config` (`get(roster-id)`: configuración global con la del roster encima, D-92). Los componentes compilados antes siguen cargando (no la importan). |
| 09-12-2026 | 0.1 (borrador) | Añadido | Textos propios: el host carga los `.ftl` de `[i18n].dir` (por defecto `locales/<idioma>/`) y los usa para los avisos del plugin (`notify-user`, D-91). |
| 09-12-2026 | 0.1 (borrador) | Añadido | `enum portrait-kind { avatar, inset }` y `domain-write.set-character-portrait(character-id, kind, image)` con la capacidad `write:characters` (D-87). El host comprueba que la imagen sea JPEG, PNG o WebP de ≤ 256 KiB. Los componentes compilados antes siguen cargando. |
| 07-12-2026 | 0.1 (borrador) | Rotura | Fuera las propuestas (D-86): `write-outcome` pierde el caso `proposed(s64)` y queda `applied \| denied`; desaparece el evento `proposal.decided`. Sin subir la versión porque el contrato sigue en borrador y solo lo usan los plugins de este repositorio (recompilados). |
| 07-12-2026 | 0.1 (borrador) | Política | `write:guild-sync`, `write:characters` y `write:identity` ya no se pueden conceder en "proponer" (D-85): esas escrituras devuelven `applied` o `denied`, nunca `proposed`. Los tipos del WIT no cambian; un plugin que ya trataba `denied` sigue funcionando. |
| 07-12-2026 | 0.1 (borrador) | Añadido | Interfaz `identity` (`complete-login`) y capacidad de escritura `identity`. `on-http` recibe la query en `url` y la cabecera `x-raidmgr-hook-base`. Los componentes compilados antes siguen cargando (no importan `identity`). |

## SDK y testkit

- `raidmgr-plugin-sdk`: bindings del WIT, tipos cómodos, macro de registro, utilidades (JSON, errores, i18n).
- `raidmgr-plugin-testkit`: el host real sobre una SQLite temporal (con la guild configurada) para probar un plugin sin levantar el core (D-35).
- Exportar desde un plugin: `raidmgr_plugin_sdk::export_plugin!(MiPlugin with_types_in raidmgr_plugin_sdk::bindings);`. Compilar con `cargo build --target wasm32-wasip2 --release`.
- Tests de contrato: `crates/raidmgr-plugin-testkit/tests/contract.rs` compila `plugin-hola` a `wasm32-wasip2` (en `target/contract`) y lo ejecuta en el host.
- `plugins-examples/hola`: plugin mínimo (un panel en la ficha del personaje y un evento) usado en los tests de contrato.
- Plugins oficiales: en el repositorio aparte `guild-manager-forever-plugins` (D-100), cada uno en `plugins/<nombre>` con sus tests de contrato en `plugins/<nombre>/tests/`. Dependen del SDK y del testkit del core por git (rama `main`).
- El SDK trae utilidades para hooks y OAuth: `query_param` y `path` (petición entrante), `header`, `redirect`, `url::{encode, decode, form}`, `basic_auth` y la constante `HOOK_BASE_HEADER`.

## Plugins previstos

| Plugin | Fase | Qué hace |
|---|---|---|
| `raidmgr/blizzard-forever` | F2 | **Hecho (07-12-2026):** "Entrar con Battle.net" (`identity`) y sincronización del roster de la guild cada hora o con "Sincronizar ahora" (altas, clase, nivel, rango y bajas), con el botón "Sincronizar ahora" en la cabecera de la pestaña Guild (gira mientras sincroniza; luego, desactivado 5 min con cuenta atrás; no admite dos a la vez, D-95, D-97) y el detalle (última sincronización, cifras, errores) en Administración → Plugins → Battle.net (D-96). Reclamo automático de los pjs de la cuenta al entrar (scope `openid wow.profile`, D-104; 10-12-2026). **Pendiente:** perfiles y gear (una vez al día, repartido), estadísticas. Código en `plugins/blizzard-forever` del repositorio `guild-manager-forever-plugins`. Ver `11-forever-referencia.md`. |
| `raidmgr/resend` | — | **Hecho (10-12-2026):** envía los correos del core (recuperar la contraseña, D-98) con la API de Resend. Exporta `send-email`; capacidad `write:email` (en directo), red `api.resend.com`, secretos `api_key` y `from`. Panel del GM con el estado y el último envío (sin destinatarios). |
| `raidmgr/warcraftlogs` | F2 | Lockouts por boss desde los reports de `forever.warcraftlogs.com`, mostrados como badge "lockout" en la convocatoria. No marca ausencias (decidido). |
| `raidmgr/discord` | F2 | Avisos (convocatoria publicada, préstamos, eventos que empiezan), comandos por interacciones HTTP, vinculación de usuarios. |
| BIS | F4 | Listas de BIS por clase; badges en la convocatoria. Necesita una fuente de datos de items distinta de la API de Blizzard (falta casi la mitad de los items de Forever). |
| Sims | F4 | Bloqueado: SimulationCraft/Raidbots no soportan Forever. Alternativa a estudiar: el motor de MythicSim. |
| Loot | F4 | Sistema de loot de la guild. |
