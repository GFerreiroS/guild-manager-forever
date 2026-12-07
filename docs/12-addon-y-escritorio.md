# 12 · Addon y app de escritorio (Fase 3, en pausa)

> **En pausa** hasta revisar el addon grande que ya usa la guild, para decidir si conviene integrarse con él, extenderlo o convivir. No implementar nada de esto todavía. Este documento recoge las ideas para no perderlas.

## Lo decidido o expresado hasta ahora

- El addon debe hacer **de forma nativa todo lo que el juego permita** (calendario, asistencia, etc.).
- Aprovechar al máximo la **comunicación entre addons** de jugadores de la guild (por ejemplo, ver en el mapa dónde está cada uno).
- El **backend** es para guardar datos y para lo que el juego no puede hacer.
- El addon es sobre todo para usarlo **fuera de instancias**.
- Idea de "páginas" dentro del juego: el companion precarga páginas enteras en SavedVariables (para no tener que hacer `/reload` a cada paso) y el addon escribe los cambios en SavedVariables para que el companion los sincronice con el servidor.
- La app de escritorio es el **puente**: lee y escribe SavedVariables y habla con el servidor (`/v1`).

## Restricciones del juego que condicionan el diseño

- Un addon no puede abrir conexiones de red. El único puente son las SavedVariables.
- El juego **lee** SavedVariables al cargar y las **escribe** solo al hacer `/reload`, logout o desconectar.
- Forever usa la API de Mainline con Lua 5.1 (`## Interface: 16001`) y el "desarme" de Midnight: dentro de encuentros, el combate y los mensajes entre addons están restringidos. Fuera de instancias funcionan.
- Mensajes entre addons: pequeños (unos 255 bytes) y con límite de envío; hay que trocear y comprimir.
- El remitente de un mensaje de addon lo pone el servidor del juego: no se puede falsificar.

## Ideas de diseño (sugerencias, no decisiones)

### Sincronización offline-first
- El addon guarda una **cola de acciones** (`id, tipo, datos, instante, versión de base`) y las muestra como "pendientes".
- El companion vigila el archivo de SavedVariables, envía la cola al core y, en la siguiente carga, escribe el estado nuevo con el resultado de cada acción (aceptada o rechazada, y por qué).
- **El core valida todo** (permisos, un roster por tamaño…). El archivo lo puede editar cualquiera a mano: la identidad sale de la cuenta autenticada en el companion, nunca de lo que diga el addon.

### "Páginas" en el juego
- En lugar de HTML/CSS, reutilizar la **UI declarativa** del contrato de plugins: el core sirve vistas como un árbol de componentes, el companion lo serializa a una tabla Lua y el addon lo pinta con frames. Así los paneles de los plugins salen gratis en el juego.
- Mantener pocos componentes y sencillos.

### Capa P2P entre jugadores
- Mensajes por el canal `GUILD` con AceComm + LibSerialize + LibDeflate.
- Replicación como en los addons de DKP: cada registro con versión o hash; al conectarse se intercambian resúmenes y se piden solo las diferencias.
- Permisos en el juego: rango de la guild (`GetGuildRosterInfo`) o una lista de oficiales firmada por el backend.
- **El companion como puente, no como requisito:** basta con que uno o dos oficiales lo tengan; el resto de la guild solo instala el addon y recibe los datos por P2P.

### Lo que puede hacer el addon directamente
- **Lockouts:** cada jugador lee `GetSavedInstanceInfo` al salir de la raid y lo difunde (segunda fuente de lockouts, junto a Warcraft Logs).
- **Asistencia alrededor de la raid:** quién está conectado, quién respondió y quién estaba en el grupo al hacer las invitaciones (`GetRaidRosterInfo`).
- **Gear:** `GetInventoryItemLink` de cada jugador (no depende de la API web).
- **Calendario:** `C_Calendar` si está disponible en Forever (hay que comprobarlo en el juego, p. ej. con `/dump C_Calendar`).
- **Mapa:** posición de los miembros conectados (`C_Map.GetPlayerMapPosition`) para reunirse o hacer summons.
- **Logística:** sign-ups, convocatorias, quién tiene lockout de qué, consumibles y avisos.

### Lo que se queda en el backend
Histórico largo, Discord, la web para quien no esté conectado, sims y BIS, y ser la fuente de verdad cuando haya conflictos.

## Proyecto relacionado

Existe una idea anterior de un addon de roster y calendario sencillo (recordatorios con el MOTD de la guild y lectura del calendario del juego), pensado sobre **RGX-Framework**. Habrá que decidir si se fusiona con este.

## Antes de empezar la F3

1. Revisar el addon que ya usa la guild: qué hace, cómo sincroniza, licencia, si acepta extensiones.
2. Comprobar en el juego (Forever 1.60.x): `C_Calendar`, mensajes de addon por `GUILD` fuera de instancias, `GetSavedInstanceInfo`, posiciones en el mapa.
3. Decidir: integrarse, extender o convivir.
4. Definir el formato de SavedVariables y la API `/v1` que usará el companion.
