# 08 · Roadmap

| Fase | Contenido | Estado |
|---|---|---|
| **F1 · MVP** | Core completo + web + reclamar personajes | Hecha (09-12-2026): 7 idiomas, textos y configuración por roster de plugins |
| **F2** | Plugins Blizzard (Forever), Warcraft Logs y Discord | — |
| **F3** | Addon del juego y app de escritorio | **En pausa** (revisar antes el addon que ya usa la guild) |
| **F4** | BIS, sims, loot, plugins de terceros y marketplace | — |

## Definición de terminado (cada paso)

- El skill `raidmgr-verificar` pasa entero (fmt, clippy sin avisos, tests, `sqlx prepare --check`, `cargo deny`).
- Tests de lo nuevo, incluidas las reglas del dominio que toque.
- Textos por Fluent (al menos `es` y `en`).
- Auditoría en toda escritura nueva.
- Documentación actualizada si cambió alguna decisión.

## F1 · Plan paso a paso

Cada paso deja el proyecto compilando y con el CI en verde.

### 1. Workspace y CI
- Workspace de Cargo con los crates de `CLAUDE.md` (vacíos, con `lib.rs`/`main.rs` mínimos).
- Lints del workspace (`[workspace.lints]`: `unsafe_code = "forbid"`, clippy `pedantic` como aviso, `unwrap_used` y `expect_used` como aviso).
- `rust-toolchain.toml`, `rustfmt.toml`, `deny.toml` (ya están en el repo).
- CI en verde (fmt, clippy, tests, deny, build `aarch64`).
- **Hecho cuando:** `cargo build` y el CI pasan.

### 2. Servidor mínimo
- Lectura de `config.toml` + variables de entorno; errores claros si falta algo.
- Axum con `/health`, trazas con `request_id`, compresión, cabeceras de seguridad.
- Assets embebidos (htmx, SortableJS, `app.js`, CSS) con caché larga.
- i18n base con Fluent (`es`, `en`) y plantilla base (layout, navegación).
- **Hecho cuando:** la página de inicio vacía responde en < 5 ms en local.

### 3. Base de datos
- Pool de SQLite con los PRAGMAs; una conexión de escritura.
- `migrations/0001_init.sql` revisada y aplicada al arrancar.
- Traducción de errores de restricción a errores de dominio.
- Tests: cada restricción rechaza lo que debe (las del documento `03-modelo-datos.md`).
- **Hecho cuando:** `cargo sqlx prepare --check` pasa y los tests de restricciones también.

### 4. Dominio
- Tipos y reglas puras en `raidmgr-domain`: pertenencias, convocatoria, préstamos, lockout por periodo, permisos (matriz completa).
- Tests unitarios + `proptest` para pertenencias y convocatoria.
- **Hecho cuando:** hay un test por cada regla de `02-dominio.md` y por cada fila de la matriz de permisos.

### 5. Login y usuarios
- Cuentas propias (usuario y contraseña), registro con aprobación, sesiones, logout (D-71 revisada).
- Logins externos por plugin con la capacidad `identity` (D-77).
- Rol desarrollador desde la configuración (nombres de usuario, D-78).
- Auditoría de registro, aprobación, login y logout.
- **Hecho cuando:** se puede registrar, aprobar, entrar y salir, y un desarrollador configurado ve las secciones de administración.

### 6. Ajustes de la guild y personajes
- Pantalla de guild: región, slug, nombre, zona horaria (IANA), idioma, mapeo de rangos.
- Alta manual de pjs (nombre + apellido), reclamo manual y aprobación.
- **Hecho cuando:** un usuario reclama un pj y un oficial lo aprueba.

### 7. Rosters y pertenencias
- Crear, editar y archivar rosters; añadir y quitar miembros; cargos; roles posibles; mínimos.
- RL vacante: aviso al GM.
- **Hecho cuando:** la web impide (con mensaje claro) un segundo roster del mismo tamaño y un segundo RL.

### 8. Instancias y bosses
- Configuración manual de instancias, bosses, periodo de reset, instante de referencia y grupo de lockout.
- Precargar las raids conocidas de Forever (Barrow Deeps 10, Hyjal Summit 20, Onyxia 40) como datos de ejemplo editables.
- Lockouts manuales (antes de tener el plugin de WCL).

### 9. Eventos
- Series semanales y eventos sueltos; generación con antelación; editar, mover y cancelar una ocurrencia.
- Conversión de hora local a UTC con la zona de la guild en cada fecha (horario de verano).
- **Hecho cuando:** una serie de "miércoles 22:00" sigue a las 22:00 tras el cambio de hora.

### 10. Sign-ups
- Estados, rol (entre los posibles en ese roster), comentario; voluntarios.
- Solo pjs reclamados.

### 11. Convocatoria
- Editor con arrastrar y soltar (y alternativa con botones), contador, mínimos, publicar.
- Préstamos con comprobación de lockout, aviso al prestado, aceptar/rechazar.
- Asistencia después de la raid.
- **Hecho cuando:** un RL monta y publica una convocatoria de 20 en menos de un minuto.

### 12. Permisos y "ver como"
- Módulo único de permisos aplicado en todas las rutas.
- "Ver como" con banner, solo lectura forzada y auditoría.
- **Hecho cuando:** hay tests HTTP que intentan cada escritura en modo "ver como" y todas se rechazan.

### 13. Auditoría
- Vista con filtros. Comprobar que toda escritura de los pasos anteriores aparece.

### 14. Notificaciones, outbox y tiempo real
- Bandeja de avisos en la web.
- Outbox escrito en la misma transacción que cada cambio.
- SSE en las páginas de evento y convocatoria.

### 15. Plataforma de plugins
- Host wasmtime: carga, precompilación, límites, concesiones, `plugin-data`, `kv`, secretos cifrados, `outbound-http` con lista de dominios, eventos y tareas programadas.
- UI declarativa pintada en los huecos de la web.
- Pantallas: plugins (permisos, configuración, estado). (La bandeja de propuestas se quitó después, D-86.)
- `raidmgr-plugin-sdk`, `raidmgr-plugin-testkit` y `plugins-examples/hola`.
- **Hecho cuando:** el plugin de ejemplo muestra un panel, recibe un evento y una escritura suya respeta la concesión.

### 16. RGPD e idiomas
- Exportar y anonimizar un usuario.
- Traducciones de de, fr, it, pt y ru (pueden empezar como borrador y revisarse con gente de la guild).

### 17. Despliegue y rendimiento
- Binario `aarch64` en el CI; guía de `07-despliegue.md` probada en una Raspberry Pi 4 real.
- Medir los objetivos de `04-arquitectura.md` con datos de prueba (150 pjs, 7 rosters, 4 semanas de eventos).
- **Hecho cuando:** los objetivos se cumplen en la Pi.

## F2 · Plugins oficiales

1. **Blizzard Forever:** ~~"Entrar con Battle.net" (capacidad `identity`)~~ y ~~sincronización del roster de la guild (cada hora)~~ hechos el 07-12-2026. Falta: perfiles y gear (diario, repartido), estadísticas (cada pocos días); reclamo automático tras el login (D-72, necesita una escritura nueva en el contrato); tolerar 404 de pjs de nivel < 10.
2. **Warcraft Logs:** lockouts por boss desde `forever.warcraftlogs.com`, con badge "lockout" en la convocatoria (no marca ausencias). Pedir permiso a WCL si el uso lo requiere.
3. **Discord:** vinculación, avisos y comandos por interacciones HTTP.

## F3 · Addon y escritorio (en pausa)

Ver `12-addon-y-escritorio.md`. Primero: revisar el addon que ya usa la guild.

## F4

BIS (con otra fuente de datos de items), sims (si hay simulador que soporte Forever), loot, apertura a terceros y marketplace.
