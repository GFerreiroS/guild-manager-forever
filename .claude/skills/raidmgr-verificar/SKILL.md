---
name: raidmgr-verificar
description: Comprobaciones obligatorias del Raid Manager antes de dar una tarea por terminada. Úsalo siempre antes de decir que algo está hecho, arreglado o listo para commit.
---

# Verificar antes de terminar

No digas que algo está terminado sin haber ejecutado estas comprobaciones en esta sesión y haber visto su salida.

## Comprobaciones
Ejecuta, en este orden, y para en el primer fallo:

1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
3. `cargo nextest run --workspace` (o `cargo test --workspace` si nextest no está instalado)
4. `cargo sqlx prepare --workspace --check` (los metadatos de las consultas están al día)
5. `cargo deny check` (licencias compatibles con MIT y avisos de seguridad)
6. Si has tocado el contrato, el host o el SDK de plugins:
   - `wasm-tools component wit wit/raidmgr-plugin.wit`
   - `cargo build --target wasm32-wasip2 -p plugin-hola` y los tests de contrato.
7. Si has tocado código que se despliega: `cargo zigbuild --release --target aarch64-unknown-linux-gnu -p raidmgr-server` (o confía en el job de CI equivalente y dilo).

## Reglas
- Si una herramienta aún no está configurada en el proyecto, dilo explícitamente. No te la saltes en silencio.
- Si algo falla, arréglalo y vuelve a ejecutar la lista desde el paso que falló. No desactives lints ni tests para que pase, salvo que el usuario lo apruebe.
- Al terminar, resume qué comprobaciones pasaron. Si algo quedó sin verificar, di qué y por qué.
- Si el cambio toca rosters, convocatoria, préstamos, lockouts o permisos, repasa también el skill `raidmgr-invariantes`.
- Si el cambio toca plugins, repasa también el skill `raidmgr-contrato-plugins`.
- Si el cambio afecta al rendimiento de páginas o escrituras, compáralo con los objetivos de `docs/04-arquitectura.md` y dilo.
