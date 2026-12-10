# 01 · Registro de decisiones

Cada decisión con su motivo. **Decidida** = la tomó el responsable del proyecto. **Propuesta** = recomendación pendiente de confirmar (no la cambies sin preguntar, pero tampoco la trates como cerrada).

Si una decisión cambia, no la borres: márcala como **Sustituida por D-XX** y añade la nueva al final.

## Producto

| ID | Decisión | Estado | Motivo |
|---|---|---|---|
| D-01 | Proyecto desde cero, mono-guild, hosteable por cualquiera | Decidida | Una instalación = una hermandad simplifica todo (permisos, datos, despliegue). |
| D-02 | No reimplementar nada: APIs públicas y servicios de terceros | Decidida | Menos código que mantener; los datos ya existen fuera. |
| D-03 | Core fino; todo lo que habla con fuera es un plugin | Decidida | Integrarse con cualquier servicio sin tocar el core; si una API cambia, solo se toca su plugin. |
| D-04 | Licencia MIT | Decidida | "Me da igual lo que hagan con él." |
| D-05 | Fases: F1 core + web · F2 plugins Blizzard, WCL, Discord · F3 addon + escritorio · F4 BIS, sims, terceros, marketplace | Decidida | Probar la plataforma de plugins pronto con plugins propios. |
| D-06 | Addon y app de escritorio en pausa hasta revisar el addon grande que ya usa la guild | Decidida | Ver si conviene integrarse con él, extenderlo o convivir. |

## Stack

| ID | Decisión | Estado | Motivo |
|---|---|---|---|
| D-10 | Core en Rust + Axum | Decidida | Máxima velocidad y consumo mínimo (~20-50 MB de RAM). |
| D-11 | Solo SQLite (modo WAL); SQL portable para poder añadir Postgres algún día | Decidida | Un archivo, sin contenedor; sobra para cientos de usuarios. Soportar dos motores duplica las pruebas. |
| D-12 | Web: HTML del servidor con Askama + htmx; SortableJS para arrastrar y un `app.js` propio de ~80 líneas para lo demás (sin Alpine.js); todo embebido | Decidida (el usuario delegó la elección). *Cambio en la F1:* Alpine.js se sustituyó por `app.js` | Lo más rápido de renderizar y sin paso de build de JS. Alpine necesita `unsafe-eval` en su build normal, incompatible con la CSP estricta; lo poco que hacía falta cabe en `app.js`. |
| D-13 | Tiempo real con SSE en **todas** las páginas (revisada el 07-12-2026; antes: solo evento y convocatoria), sin recargar nunca: navegación y formularios con `hx-boost` | Decidida | Si alguien se apunta mientras el RL monta la convocatoria, la pantalla se actualiza sola; igual con registros pendientes, sincronizaciones, propuestas… |
| D-14 | Despliegue = un binario + un `.db`; x86_64 y aarch64 de primera clase | Decidida | Hostearlo en una Raspberry Pi 4 o en una VPS ARM. |
| D-15 | Rendimiento: las páginas nunca esperan a una API externa | Decidida | Los plugins guardan los datos en el core y la web lee de SQLite. |

## Plugins

| ID | Decisión | Estado | Motivo |
|---|---|---|---|
| D-20 | Plugins como componentes WASM (Component Model) ejecutados con wasmtime; contrato en WIT | Decidida | Velocidad casi nativa, en el mismo proceso (cabe en la Pi), aislados y en cualquier lenguaje. Rust se compila a WASM. |
| D-21 | Plugins de primera parte en Rust | Decidida | "Los plugins también tienen que performar." |
| D-22 | Los escriben el responsable y terceros | Decidida | Necesita aislamiento y permisos reales. |
| D-23 | Los plugins leen, proponen y escriben | Revocada el 07-12-2026 por D-86 | |
| D-24 | Toda escritura devuelve aplicada / propuesta / denegada; el modo lo decide la concesión del GM; por defecto, **proponer** | Revocada el 07-12-2026 por D-86 | El plugin hace el trabajo pesado y la decisión sigue siendo humana. |
| D-25 | Cola de propuestas en el core | Revocada el 07-12-2026 por D-86 | |
| D-26 | Instalación por concesión global, configuración global con override por roster | Decidida (recomendación aceptada) | Mono-guild: instancia = guild. |
| D-27 | Instalación hoy: copiar el `.wasm` a mano en `plugins/`. Mañana: marketplace | Decidida | |
| D-28 | Desde el marketplace instalan **desarrollador y GM**; firma y hash verificados; permisos nuevos exigen re-aprobación | Decidida | |
| D-29 | Los datos de un plugin son legibles por todos los plugins, sin permiso, salvo lo que su dueño marque como privado; secretos y almacén privado nunca se comparten; solo el dueño escribe | Decidida (la excepción de privados es propuesta) | Permite plugins que son framework de otros plugins. Lo privado evita que un plugin de terceros lea, por ejemplo, IDs de Discord. |
| D-30 | Llamadas entre plugins mediadas por el host; eventos propios `plugin.<id>.<nombre>`; dependencias declaradas con versión | Propuesta | |
| D-31 | UI de plugins declarativa (sin HTML) | Decidida | Seguridad (sin XSS) y coherencia visual. Futuro: el addon podría pintar los mismos paneles. |
| D-32 | Un plugin no recibe sus propios eventos; entrega al menos una vez con ID único | Propuesta | Evita bucles y duplicados. |
| D-33 | Límite de tiempo y memoria por llamada; un plugin que falla N veces seguidas se desactiva y avisa | Propuesta | |
| D-34 | Versionado del contrato: lo que se añade es menor; lo que rompe es mayor, y el host soporta la anterior un tiempo | Decidida | |
| D-35 | SDK de Rust y `raidmgr-plugin-testkit` para tests: el host **real** (wasmtime, concesiones, límites) sobre una SQLite temporal con la guild configurada, en vez de un host simulado en memoria | Propuesta (cambiada en la F1) | Que cualquiera pruebe su plugin sin levantar el core, y contra el mismo código que lo ejecutará: un simulador se desincronizaría del host. |
| D-36 | Discord por interacciones HTTP (sin conexión permanente al gateway); vía alternativa: proceso externo que hable con la API | Propuesta | Encaja en el modelo de plugin WASM. |
| D-37 | Salida HTTP de los plugins por una interfaz propia del host (no `wasi:http` directo) | Propuesta (en esta documentación) | El host aplica la lista de dominios, timeouts y límites, y el contrato es síncrono y simple. |
| D-38 | Los `.wasm` se precompilan una vez (caché de wasmtime) | Propuesta | En la Pi, compilar cuesta segundos; así los arranques son instantáneos. |

## Dominio

| ID | Decisión | Estado | Motivo |
|---|---|---|---|
| D-40 | Rosters con nombre, no ligados a ninguna raid ni contenido | Decidida | "Son grupos, porque no todos pueden entrar a una raid." |
| D-41 | Tamaños 10, 20 y 40 (configurables) | Decidida | Forever tiene raids de 10 (Barrow Deeps). |
| D-42 | Un personaje: como máximo **un roster por tamaño** | Decidida | Regla original 1×20 + 1×40, ampliada a 10. |
| D-43 | 1 RL por roster y X oficiales; son cargos del personaje dentro del roster; un mismo jugador puede ser RL con distintos pjs | Decidida | |
| D-44 | Si el RL se va, el roster queda con el puesto vacante y avisa al GM | Decidida | Que el roster nunca quede bloqueado. |
| D-45 | Sin titulares ni suplentes: todos son miembros y el RL elige en cada raid | Decidida | Sustituye a la idea inicial de titulares/suplentes. |
| D-46 | Roles posibles (tank/heal/dps) **por roster**; el rol de cada raid se elige en el sign-up | Decidida | Un pj puede ser tank en un roster y dps en otro. |
| D-47 | Mínimos de tanks y heals configurables por roster; sin mínimos por clase | Decidida | |
| D-48 | Horario por roster, lo deciden el RL y el GM (oficiales de guild en su defecto); los choques de horario entre rosters no importan | Decidida | |
| D-49 | Sign-up: sí / no / tarde / tentative / bench, con comentario opcional | Decidida | "Bench": puede venir, pero no tiene asegurado entrar (como el banquillo en el fútbol). |
| D-50 | Asistencia: además, "ausente sin avisar", que marca quien convoca después de la raid | Propuesta (aceptada sin objeciones) | Asistencia honesta. |
| D-51 | Convocan: RL, oficiales del roster, oficiales de guild y GM (y el desarrollador) | Decidida | |
| D-52 | Préstamo: solo si el pj no tiene lockout de esos bosses; lo añade quien convoca; el pj puede ofrecerse como voluntario; el prestado recibe aviso y puede rechazar | Decidida | Quien convoca sabe qué hueco le falta. |
| D-53 | Lockouts: Warcraft Logs como fuente principal (el plugin marca lockouts, no ausencias); el addon como segunda fuente (F3); si alguien va con un pug que no loguea, es su responsabilidad avisar | Decidida | |
| D-54 | Reset y lockout configurables por instancia (con grupos de lockout compartido) | Decidida | En Forever el reset semanal es "plan actual" y no se sabe si Barrow Deeps y Hyjal comparten lockout. |
| D-55 | Personajes sin reclamar pueden estar en rosters y convocatorias, pero no apuntarse | Decidida (lo de no apuntarse es propuesta) | Los oficiales montan grupos antes de que todos se registren. |
| D-56 | Los usuarios pueden tener alts sin reclamar | Decidida | |
| D-57 | Rosters los crean el GM y los oficiales de guild | Decidida | |
| D-58 | Identidad del pj: `(región, nombre, apellido)` como búsqueda y el `id` del perfil de Blizzard como clave estable | Propuesta (derivada de la investigación de la API) | Forever no tiene reinos; los pjs son únicos por región con nombre + apellido; el `id` sobrevive a un cambio de nombre. |

## Core y plataforma

| ID | Decisión | Estado | Motivo |
|---|---|---|---|
| D-60 | Auditoría de toda escritura, append-only | Decidida | Saber siempre quién cambió qué. |
| D-61 | Sincronización con la guild: quien sale pierde sus pertenencias y sign-ups (sin borrar historial) | Decidida | |
| D-62 | API versionada (`/v1`) para clientes externos | Decidida | |
| D-63 | Notificaciones como eventos del core; los plugins deciden cómo entregarlas | Decidida | |
| D-64 | Eventos recurrentes con excepciones; se generan con unas semanas de antelación | Decidida | Cada evento se puede editar o cancelar por separado. |
| D-65 | Una sola zona horaria (IANA) que configura el GM; UTC interno | Decidida | "No quiero un lío con eso." |
| D-66 | Idiomas: los del cliente europeo de WoW (en, es, de, fr, it, pt, ru) | Decidida | La API de Blizzard ya da nombres en esos idiomas. |
| D-67 | Exportar y borrar datos de un usuario (RGPD) | Decidida | |
| D-68 | Copias con un comando / continuas (Litestream) | Decidida | |
| D-69 | Rol **desarrollador**: todos los permisos sin ser GM ni oficial; va asociado al usuario; solo se asigna en la configuración del servidor; visible para el GM; auditado; no se salta las reglas del dominio | Decidida | |
| D-70 | **Ver como**: lo usan desarrollador, GM y oficiales de guild; solo lectura forzada en el servidor; solo hacia usuarios con permisos iguales o menores (el desarrollador, cualquiera); auditado; secretos ocultos | Decidida (lo de "iguales o menores" es propuesta) | Depurar permisos sin pedir capturas. |
| D-71 | **Cuentas propias** con nombre de usuario y contraseña (argon2id); el registro queda pendiente hasta que un oficial de guild, el GM o un desarrollador lo aprueba. Battle.net, Discord, etc. son **logins externos que aporta un plugin** (capacidad `identity`, D-77): con sesión, vinculan la cuenta; sin sesión, entran con ella o crean un registro pendiente | Decidida (revisada el 07-12-2026; antes: login con Battle.net en el core) | El core no depende de ningún servicio externo; la guild puede funcionar sin app de Battle.net. |
| D-72 | Reclamar personajes: automático si la cuenta de Battle.net los lista; si no, manual con aprobación de un oficial | Propuesta (pasa al plugin `blizzard-forever`, F2) | Con D-71 revisada, el core no tiene token de Battle.net: el reclamo automático lo hará el plugin tras su login. Hace falta una escritura nueva en el contrato para reclamar en nombre del usuario. |
| D-73 | Sesiones propias en SQLite (`user_session`, migración 0002): token aleatorio en cookie, en la BD solo su SHA-256; "ver como" vive en la sesión | Propuesta (F1) | Sustituye a `tower-sessions`: menos dependencias, borrar sesiones al anonimizar es una consulta y el estado de "ver como" queda en el servidor. |
| D-74 | ~~Entrada de desarrollo sin Battle.net (feature `dev-login`)~~ | Descartada (07-12-2026) | Con cuentas propias (D-71) ya se entra en local sin Battle.net; la feature y `security.dev_login` se han quitado. |
| D-75 | Los avisos que crea un plugin (`notify-user`) usan la clave `plugin-<editor>-<nombre>-<kind>`; los textos del plugin aún no se cargan (se ve la clave) | Hecha (09-12-2026, D-91) | Un plugin no puede hacerse pasar por un aviso del core. Cargar los `.ftl` de `[i18n]` del plugin queda pendiente. |
| D-76 | Cada plugin tiene una instancia viva (un `Store` de wasmtime) que se recrea tras un trap o al cambiar estado, concesiones, configuración o secretos; las llamadas a un mismo plugin van en serie | Propuesta (F1) | `init` se llama una vez por instancia y el plugin puede guardar estado en memoria; un trap no deja estado corrupto. Las llamadas entre plugins esperan con límite para evitar bloqueos mutuos. |
| D-77 | Capacidad de plugin **`identity`** (escritura): el plugin solo afirma «el navegador de este `state` es dueño de esta cuenta externa» con `identity.complete-login`; el core crea sesiones y cuentas. Solo funciona con la concesión en modo **directo** (proponer no tiene sentido aquí). El intento va atado al navegador con una cookie (`rm_ext`) y es de un solo uso y 10 minutos | Propuesta | Evita que un plugin cree sesiones o cuentas activas, y que alguien cuele su cuenta externa en el navegador de otro. |
| D-78 | `security.developers` lista **nombres de usuario** (sin distinguir mayúsculas); su registro se activa sin aprobación, y si ya tenía una cuenta pendiente (se registró antes de estar en la lista) se aprueba al entrar con su contraseña, auditado. Una cuenta creada por un login externo nunca toma el nombre de un desarrollador | Propuesta | Es la forma de tener a alguien que apruebe a los demás en una instalación nueva. Riesgo: si el desarrollador no se registra pronto, otro podría registrar ese nombre (se avisa al arrancar si la lista está vacía). |
| D-79 | Tras 10 intentos fallidos de login con un mismo usuario, se bloquea 15 minutos (en memoria) | Propuesta | Frena la fuerza bruta. Se pierde al reiniciar, lo cual es aceptable. |
| D-80 | El plugin `blizzard-forever` solo da de baja pjs que **ya vio** en el roster (con `blizzard_id`) y de la región de la guild; si el roster llega vacío, no da de baja a nadie. Los pjs sin apellido en el roster se omiten | Propuesta | Un alta manual nunca vista o un fallo de la API no deben sacar a nadie de la guild (bajas cierran pertenencias y retiran sign-ups). |
| D-81 | El plugin no repite cada hora una propuesta que sigue pendiente (guarda su huella en su `kv`) | Descartada (07-12-2026, D-85: las sincronizaciones ya no se proponen) | Con `write:guild-sync` en "proponer", 282 miembros llenarían la bandeja cada hora. |
| D-82 | "Entrar con Battle.net" pide solo el scope `openid` (id de cuenta y BattleTag) | Propuesta | Es lo mínimo para identificar la cuenta. El reclamo automático (D-72) necesitará `wow.profile`. |
| D-83 | Plugins oficiales en `plugins-official/<nombre>`, dentro del workspace; `scripts/install-plugins.sh` los compila e instala | Propuesta | Mismo CI, lints y tests que el core; se instalan como cualquier plugin de terceros. |
| D-84 | Tiempo real: **un stream SSE por pestaña** (`/live?path=`). El servidor decide qué temas vigila cada página por su ruta y solo envía "esto cambió", nunca datos; la página se vuelve a pedir con la sesión y se cambia el `<main>`. No se pisa lo que el usuario está escribiendo, arrastrando o enviando: se espera, y mientras las zonas `data-live-part` sí se refrescan. Los cambios por zona salen de la auditoría (tipo de entidad); los del almacén de un plugin, de sus escrituras (salvo al pintar un panel) | Propuesta | Una sola conexión por pestaña (el navegador limita a 6 por origen en HTTP/1.1). Sin datos en el stream, los permisos y el "ver como" no cambian. Una actualización de la app puede requerir recargar para coger CSS y JS nuevos (aceptado). |
| D-85 | Las escrituras de **sincronización** (`guild-sync`, `characters`) y la de **identidad** solo admiten "directo" o "nada", nunca "proponer"; al instalar un plugin empiezan en "nada". Las propuestas pendientes de sincronizaciones caducaron al migrar (0004) | Superada el 07-12-2026 por D-86 (ya no hay propuestas en ningún caso) | La primera sincronización generó 282 propuestas, una por pj: imposible de revisar, y aceptarlas tarde aplicaría datos viejos. Proponer sigue para escrituras puntuales (sign-ups, asistencia, lockouts, avisos). |
| D-86 | **Sin propuestas.** Cada escritura de un plugin se concede en "directo" (se aplica) o "nada" (se deniega); al instalar un plugin, todas sus escrituras empiezan en "nada" y el GM las activa. Fuera la cola, la bandeja, la página `/proposals`, los permisos de decidir propuestas, la caducidad y el evento `proposal.decided`. En el WIT, `write-outcome` queda en `applied | denied`. Migración 0005: las concesiones en "proponer" pasan a "nada" y se borra la tabla `proposal` | Decidida (07-12-2026) | "En papel me gustó, en la práctica es horrible": la primera sincronización llenó la bandeja con 282 propuestas, aceptarlas tarde aplica datos viejos y nadie revisa cambio a cambio. El control del GM sigue: decide qué puede escribir cada plugin y todo queda auditado. |
| D-87 | **Retratos de personajes y rediseño de la web.** El core guarda el retrato de cada pj (`character_portrait`, migración 0006: `avatar` e `inset`, JPEG/PNG/WebP comprobados por sus bytes, ≤ 256 KiB) y lo sirve en `/characters/{id}/portrait/{kind}` con ETag; sin imagen, un SVG con las iniciales sobre el color de la clase. Los trae el plugin `blizzard-forever` (escritura `set-character-portrait`, capacidad `characters`, solo de `render.worldofwarcraft.com`), cada minuto los pjs que nunca se miraron o hace más de un día (hasta 50 o 20 s por pasada; revisión 09-12-2026), y solo escribe si cambia el hash. La web pasa a un sistema visual tipo Apple (HIG): fuente del sistema, listas agrupadas, iconos SVG, avatar con anillo del color de clase, controles segmentados e interruptores, barra lateral en escritorio y barra de pestañas en móvil | Propuesta (09-12-2026) | "No quiero full texto y no sé qué estoy mirando". Las imágenes se guardan en la BD para que las páginas nunca esperen a una API externa y funcionen sin Blizzard. |
| D-88 | Cada tarea programada de un plugin guarda su **último error** (`plugin_schedule_run.last_error`, migración 0007) y lo escribe en el log del plugin. La página del plugin enseña sus tareas (última vez, próxima, error) y la lista de plugins marca los que tienen una tarea fallando. Si el servidor arrancó sin `RAIDMGR_SECRET_KEY`, las páginas de plugins lo avisan | Propuesta (09-12-2026) | La sincronización del roster falló días sin que nadie lo viera ("sin clave de secretos"): solo quedaba `error` en una tabla interna. |
| D-89 | **Pensado para gente que no se maneja con la web.** En el inicio, "¿Vas a ir?" con botones grandes para responder con un toque ("Voy", "Voy de Tanque/Sanador/DPS" si puede varios roles, "No puedo"), agrupado por raid, las 3 próximas abiertas y el resto plegadas; el sign-up acepta `back` (solo rutas locales) para volver al inicio. Tras cada cambio que sale bien, un aviso "Guardado ✓". Letra base de 17 px, opciones de respuesta grandes en la raid y un formulario no admite un segundo toque mientras se envía | Propuesta (09-12-2026) | La guild tiene mucha gente de 40+ que solo quiere decir si va. Antes había que entrar en cada raid y no había confirmación de que algo se guardó. |
| D-90 | **Estadísticas de asistencia** (Q12): de las raids no canceladas en las que el pj estuvo convocado y se marcó su asistencia, % que vino; llegar tarde cuenta como venir y las justificadas no cuentan. Ventana de 4, 8 (por defecto) o 12 semanas. En la página del roster (barra por miembro) y en la ficha del pj (por roster) | Propuesta (09-12-2026) | Es la propuesta de Q12. Solo cuenta lo marcado: sin asistencia marcada no se inventa nada. |
| D-91 | **Textos propios de los plugins** (D-75): el host carga `<carpeta del plugin>/<[i18n].dir>/<idioma>/*.ftl` (por defecto `locales`, solo subcarpetas del plugin, ≤ 256 KiB por fichero) y los avisos `plugin-<editor>-<nombre>-<kind>` buscan `<kind>` ahí (idioma del usuario → inglés → cualquiera); si no está, la clave del core. Siempre se muestran escapados | Propuesta (09-12-2026) | Cierra D-75. |
| D-92 | **Configuración por roster** de los plugins: nueva interfaz del contrato `config.get(roster-id)` con la global y la del roster encima (claves de primer nivel). Una configuración de roster desactivada oculta los paneles del plugin en ese roster y en sus raids | Propuesta (09-12-2026) | Se guardaba pero el plugin solo veía la global. Añadir una interfaz es una versión menor: los componentes ya compilados siguen cargando. |
| D-93 | **Permisos configurables por rango.** El GM decide en Administración → Permisos qué ve y edita cada rango de la guild y los cargos RL y oficial de roster (estos solo en su roster), por áreas con «ver» y «editar». Lo no tocado sigue la matriz de `docs/02` (tabla `permission_override`, migración 0008, solo diferencias). Todo es configurable salvo: GM y desarrollador lo pueden todo; plugins, ajustes de guild, rangos y permisos son solo del GM (si no, quien los tuviera podría darse más permisos); reclamar y los datos propios, siempre. "Ver como" pasa a comparar permisos área por área. Las tareas de plugins se miran cada 15 s en vez de cada minuto, para que `every = "1m"` se cumpla | Hecha (09-12-2026) | "Quiero algo similar a la pantalla de permisos de AMCO". El usuario eligió por rango y todo configurable. |
| D-94 | **Permisos de personas por plugin.** En Administración → Permisos hay dos apartados, «La web» y «Plugins». En «Plugins» se elige un plugin y cada rango tiene «Ver» (sus paneles; los que no se pueden ver ni se piden al plugin) y «Usar» (sus botones; el servidor rechaza la acción y la web los esconde). Por defecto, todos ven y usan; el GM siempre. Van solo por rango (no por cargo de roster). Se guardan en `permission_override` con área `plugin:<id>`, sin migración nueva. Es distinto de lo que el plugin puede hacer por su cuenta (concesiones, D-86), que sigue en la página de cada plugin, enlazada desde aquí y al revés | Hecha (09-12-2026) | "Los permisos tienen que ir por plugin, separado de manera intuitiva". |
| D-95 | **"Sincronizar ahora" en la pestaña Guild, con límites.** Los paneles del hueco `guild-page` salen también arriba de la pestaña Guild (no solo en Administración → Guild, que es del GM), así que «Ver» y «Usar» de D-94 tienen efecto. Battle.net: cualquier rango puede pulsar el botón (por defecto), pero si ya hay una sincronización pedida nadie puede pedir otra, y tras cualquier sincronización (manual o la de cada hora) el botón espera 5 min, para no saturar la API. Una pasada sin secretos o sin slug no cuenta. Si dos personas pulsan a la vez, la segunda no hace nada (no cuenta como fallo del plugin) | Hecha (10-12-2026) | "Que todos los rangos puedan darle, pero con límites: si ya hay una sincronización en curso nadie puede darle, y después 5 min". |
