---
name: raidmgr-contrato-plugins
description: Reglas del contrato de plugins WASM del Raid Manager. Úsalo al tocar el WIT, el manifiesto, las funciones del host, los eventos, la UI declarativa, el SDK o cualquier plugin.
---

# Contrato de plugins

Los plugins son componentes WebAssembly (Component Model) que ejecuta el core con wasmtime. Terceros escribirán contra este contrato, así que cada cambio se trata como un cambio de API pública. Detalle completo en `docs/05-plugins.md`; contrato en `wit/raidmgr-plugin.wit`.

## Forma del contrato
- Paquete WIT `raidmgr:plugin@<versión>` (hoy 0.1.0, borrador).
- El plugin exporta `handler`: `init`, `on-event`, `on-schedule`, `on-http`, `render-panel`, `on-action` y `call`.
- El host importa al plugin: `domain-read`, `domain-write`, `plugin-data`, `kv`, `secrets`, `outbound-http`, `events`, `plugins` y `logging`.
- El manifiesto `plugin.toml` declara: versión de API, capacidades de lectura y escritura, dominios de red, eventos suscritos, tareas programadas, secretos, esquemas de configuración y datos, huecos de UI, funciones exportadas y dependencias.

## Reglas
1. **Versionado** (D-103): el WIT se queda en `raidmgr:plugin@0.1` y puede cambiar cuando haga falta. Un cambio que rompa obliga a recompilar los plugins del repositorio oficial y publicarlos en `dist/` en el mismo cambio; sin periodo de transición. Apunta cada cambio en el changelog de `docs/05-plugins.md`.
2. **Permisos en el host**: cada función del host comprueba la concesión antes de actuar. Nunca confíes en lo que el plugin dice de sí mismo.
3. **Escrituras**: devuelven `applied | denied`. El modo (directo / nada) lo decide la concesión del GM, no el plugin. Para un plugin nuevo, el modo por defecto es **nada**: el GM activa cada escritura a mano. Excepción: `identity` empieza en **directo** (D-104). No hay propuestas (D-86). Una escritura de plugin pasa por la misma validación de dominio, transacción y auditoría que la de un usuario.
4. **Eventos**: entrega al menos una vez, con `uid` (ULID) para que el plugin ignore duplicados. Un plugin no recibe los eventos que él mismo provoca. El evento se escribe en el outbox en la misma transacción que el cambio. Los plugins emiten eventos propios como `plugin.<id>.<nombre>`.
5. **Visibilidad de datos**: `plugin-data` es legible por todos los plugins (permite plugins-framework), salvo lo que su dueño marque como privado. `kv` y los secretos nunca se comparten. Solo el dueño escribe en sus datos; los demás le llaman a través del host (`plugins.call`).
6. **Llamadas entre plugins**: mediadas por el host, con límite de tiempo y auditoría, contra el esquema que el proveedor declara. Las dependencias se declaran en el manifiesto con versión.
7. **UI**: solo componentes declarativos (`heading`, `text`, `pairs`, `badge`, `table`, `link`, `button`). Nunca HTML ni scripts de un plugin. Los enlaces, solo http(s).
8. **Red**: solo por `outbound-http` y solo hacia los dominios del manifiesto. El host aplica timeout y tamaño máximo. No se expone `wasi:http` directamente.
9. **Sin acceso a archivos** ni a variables de entorno del host.
10. **Límites**: tiempo y memoria por llamada (valores en `config.example.toml`). Un plugin que falla N veces seguidas se desactiva y avisa al GM.
11. **Instalación**: desde el marketplace (D-100): repositorios git con `dist/<editor>__<nombre>/`; se instala, actualiza y desinstala sin reiniciar (D-102). Identidad `editor/nombre` y hash del binario en BD; sin firma (D-103). Una actualización que pida permisos nuevos los deja denegados hasta que el GM los apruebe.
12. **Marketplace**: instalar, actualizar, desinstalar y añadir marketplaces solo lo pueden hacer el **desarrollador** y el **GM**, nunca oficiales ni plugins. La página muestra los permisos nuevos antes de actualizar. Cada instalación, actualización y desinstalación queda en la auditoría. El core solo llama a git cuando el GM lo pide (D-101).
13. **Precompilación**: los `.wasm` se compilan una vez a la caché de wasmtime al instalar.

## Al cambiar el contrato
- Actualiza a la vez el WIT, el host, el SDK de Rust, el testkit (host simulado) y `docs/05-plugins.md`.
- Valida el WIT: `wasm-tools component wit wit/raidmgr-plugin.wit`.
- Añade o ajusta un test de contrato con `plugins-examples/hola` compilado a `wasm32-wasip2`.
- Documenta el cambio en el changelog del contrato (`docs/05-plugins.md`) indicando si añade o rompe, y recompila los plugins del repositorio oficial.
