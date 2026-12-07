# 06 · Web

## Principios

- **HTML del servidor.** Plantillas Askama compiladas; htmx cambia fragmentos. Nada de SPA.
- **Instantánea.** Objetivo: < 20 ms de servidor por página en la Raspberry Pi 4 y < 100 KB por página.
- **Móvil primero.** Mucha gente se apuntará desde el móvil.
- **Tiempo real en todas las páginas** con SSE y sin recargar nunca (D-13, D-84; ver 04 · Tiempo real).
- **JS mínimo:** htmx 2.x, SortableJS para arrastrar en la convocatoria y `assets/app.js` para lo demás (D-12). Todo vendorizado y embebido; sin CDN ni scripts en línea (CSP estricta).
- **Accesible:** HTML semántico, foco visible, contraste suficiente, todo usable con teclado (arrastrar tiene alternativa con botones).
- **Textos por clave Fluent**, nunca escritos en la plantilla. Fechas en la zona de la guild.
- La web **oculta** lo que no puedes hacer, pero quien **impide** es el servidor.

## Navegación

```
Inicio · Calendario · Rosters · Mis personajes · [Administración] · [Bandeja de propuestas] · Avisos · Perfil
```

Lo que va entre corchetes solo aparece con permisos.

## Pantallas de la Fase 1

### Entrar y registrarse
- Usuario y contraseña; enlace a "Crear cuenta".
- Registro: usuario, contraseña (dos veces). Al enviarlo: "pendiente de aprobación".
- Un botón "Entrar con …" por cada plugin activo que ofrece login (`identity`).

### Perfil (además de idioma y RGPD)
- Cambiar o crear contraseña.
- Cuentas vinculadas: vincular las de los plugins de login y desvincularlas (no la última forma de entrar).

### Inicio
- Mis próximas raids (de todos mis pjs): fecha y hora local, roster, instancia, mi estado de sign-up y si estoy convocado.
- Eventos pendientes de responder.
- Avisos sin leer (préstamos, convocatorias publicadas, rosters sin RL si soy GM).

### Calendario
- Semana actual y siguientes, por día, con todos los rosters (filtrable por roster y por mis pjs).
- Cada evento: hora local, roster, instancia, estado, número de apuntados por rol.

### Rosters
- Lista agrupada por tamaño (10, 20, 40), con RL, número de miembros y próximo evento.
- Botón "Crear roster" (oficiales de guild, GM).

### Detalle de roster
- Cabecera: nombre, tamaño, mínimos, RL (o "Puesto vacante").
- Miembros: pj, clase, cargo, roles posibles; acciones según permisos (añadir, quitar, cambiar cargo, editar roles).
- Al añadir un pj que ya está en otro roster del mismo tamaño: mensaje claro con el nombre de ese roster.
- Series y próximos eventos; crear serie o evento suelto.
- Paneles de plugins (hueco `roster-page`).

### Evento
- Cabecera: roster, instancia, fecha y hora local, estado, notas.
- **Mi sign-up** (por cada pj mío que pueda apuntarse): estado, rol (solo los posibles en ese roster), comentario opcional. Un clic y guardado.
- Sign-ups agrupados por estado y rol, con comentarios. Lista aparte de **voluntarios**.
- **Convocatoria**:
  - Todos la ven cuando está publicada.
  - Quien convoca la edita: arrastra desde sign-ups y voluntarios a columnas Tank / Heal / DPS. Contador "x / tamaño".
  - Avisos en vivo: mínimos de tanks/heals sin cubrir, lockout de un préstamo, préstamo pendiente o rechazado.
  - Añadir préstamo: buscador de pjs de fuera del roster (con indicación de lockout).
  - Botón "Publicar" (notifica a los convocados).
- Después de la raid: asistencia por pj (presente, tarde, ausente sin avisar, excusado).
- Paneles de plugins (huecos `event-page` y `lineup-row`).
- Se actualiza sola por SSE.

### Mis personajes
- Mis pjs reclamados: clase, nivel, rosters (con cargo y roles).
- Reclamar otro pj: buscador por nombre y apellido; queda pendiente de aprobación.
- Paneles de plugins (hueco `character-page`).

### Avisos
- Bandeja de notificaciones, marcar como leídas.

### Perfil
- Idioma.
- Vincular Discord (Fase 2).
- Exportar mis datos (JSON) y borrar mi cuenta (RGPD).

### Bandeja de propuestas
- Propuestas de plugins pendientes de mi ámbito (mis rosters o globales): plugin, acción, motivo, vista previa del cambio.
- Aceptar / Rechazar (con comentario opcional). Historial.

### Administración
| Sección | Quién | Contenido |
|---|---|---|
| Guild | GM, dev | Región, guild, zona horaria (selector IANA), idioma por defecto, mapeo de rangos |
| Personajes | Of. guild, GM, dev | Aprobaciones de reclamo, alta manual, pjs que salieron de la guild |
| Instancias | GM, dev | Instancias, bosses, periodo de reset, instante de referencia, grupo de lockout |
| Plugins | GM, dev (RL en su roster) | Instalados, permisos pedidos y concedidos, configuración, secretos, estado, errores, logs, activar por roster |
| Auditoría | Of. guild, GM, dev | Filtros por entidad, actor y fechas; antes/después |
| Ver como | Dev, GM, of. guild | Elegir usuario (solo con permisos iguales o menores; dev: cualquiera) |
| Cuentas nuevas | Oficial de guild, GM, dev | Registros pendientes: aprobar o rechazar |
| Desarrolladores | GM, dev | Lista de solo lectura de los nombres de usuario con el rol y si ya se han registrado (se asigna en la configuración del servidor) |

## "Ver como"

- Banner fijo arriba: "Viendo como **X** · solo lectura · [Salir]".
- Todos los formularios y botones de escritura desactivados; aunque se fuerce, el servidor rechaza la escritura.
- Secretos y vinculaciones ocultos igual.

## Componentes de la UI declarativa de plugins

| Componente | Cómo se pinta |
|---|---|
| `heading` | Título del panel |
| `text` | Párrafo |
| `pairs` | Lista de definición (clave: valor) |
| `badge` | Etiqueta de color: info, ok, warn, danger |
| `table` | Tabla simple con cabecera |
| `link` | Enlace externo (`rel="noopener noreferrer"`, solo http/https) |
| `button` | Botón htmx que llama a `on-action`; con confirmación si la pide |

En `lineup-row` solo se muestran badges (hay poco espacio).

## Estilo

- CSS propio, pequeño, con variables (modo claro y oscuro según el sistema).
- Sin framework de CSS pesado. Si hace falta uno, que sea sin clases o muy ligero.
- Colores de clase de WoW para los nombres de pjs.
