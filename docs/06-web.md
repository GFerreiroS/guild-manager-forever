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
- **Lo justo para el usuario medio** (40+, poca experiencia con internet). El usuario promedio no necesita ver información que no entiende: en las páginas de todos, un botón y como mucho una frase corta de estado. Cifras internas, ids, nombres técnicos, errores y pasos de configuración solo en Administración. Ejemplo: en la pestaña Guild, Battle.net es solo "Sincronizar ahora"; la última sincronización, altas, bajas y errores están en Administración → Plugins → Battle.net (D-96).

## Navegación

```
Inicio · Calendario · Rosters · Guild · Mis personajes · [Administración] · Avisos · Perfil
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
- **"¿Vas a ir?"** (D-89): cada raid sin responder de mis pjs, con botones grandes para responder con un toque ("Voy", o "Voy de Tanque/Sanador/DPS" si el pj puede varios roles, y "No puedo"). Agrupado por raid; las 3 próximas abiertas y el resto plegadas. Tras responder se vuelve al inicio.
- La próxima raid destacada y la lista de las siguientes, con el estado de cada pj mío (icono) y si estoy convocado.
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
- **Asistencia** (D-90): % por miembro en las últimas 4, 8 u 12 semanas, con presente / tarde / ausente / justificada.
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

### Guild

Todos los pjs que siguen en la guild, en fichas con su retrato, agrupados por rango (los sin rango al final). Arriba, cuántos hay, reclamados y sin reclamar; filtro por clase (con el número de cada una) y búsqueda por nombre o apellido. Cada ficha lleva a la del pj. La ve cualquier usuario con sesión.
En la cabecera, a la altura del título y en el lado contrario, los botones del hueco `guild-actions`: con Battle.net, "Sincronizar ahora". Al pulsarlo, gira (flechas en círculo) hasta que termina; luego queda desactivado con una cuenta atrás m:ss debajo, sin texto (D-95, D-97).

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

### Administración
| Sección | Quién | Contenido |
|---|---|---|
| Guild | GM, dev | Región, guild, zona horaria (selector IANA), idioma por defecto, mapeo de rangos |
| Permisos | GM, dev | Un selector con cada rango y los cargos RL / oficial de roster; por cada área, interruptores grandes «Ver» y «Editar» que guardan al tocarlos, marca «cambiado» y «Volver a los valores por defecto» (D-93). Apartado «Plugins»: una pestaña por plugin con cada rango y sus interruptores «Ver» y «Usar» (D-94) |
| Personajes | Of. guild, GM, dev | Aprobaciones de reclamo, alta manual, pjs que salieron de la guild |
| Instancias | GM, dev | Instancias, bosses, periodo de reset, instante de referencia, grupo de lockout |
| Plugins | GM, dev (RL en su roster) | Instalados, permisos pedidos y concedidos, configuración, secretos, estado, errores, logs, activar por roster. En la página de cada plugin, su panel `plugin-admin` con el detalle técnico (D-96) |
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
| `button` | Botón htmx que llama a `on-action`; con confirmación si la pide. Estado: listo, trabajando (flechas girando) o esperando (desactivado, cuenta atrás m:ss debajo) |

En `lineup-row` solo se muestran badges (hay poco espacio). Debajo del título del panel no se muestra el id del plugin (no le dice nada al usuario).

## Estilo

Sistema visual inspirado en las Human Interface Guidelines de Apple (D-87), en `assets/app.css`:

- **CSS propio con variables** (modo claro y oscuro según el sistema). Sin framework.
- **Fuente del sistema**, títulos grandes y listas agrupadas con esquinas redondeadas.
- **Material translúcido solo en la navegación**: barra lateral en escritorio (≥ 60rem); barra superior y barra de pestañas en móvil.
- **Un solo color de acento** (dorado) y colores de estado semánticos. Roles: tanque azul, heal verde, dps rojo.
- **Iconos** en `assets/icons.svg` (sprite, `<use href>`); nada de texto suelto para lo que se entiende con un icono.
- **Avatar del pj** con anillo del color de su clase (clase `c-N`). La imagen sale de `/characters/{id}/portrait/{avatar|inset}`; sin retrato, un SVG con las iniciales.
- **Controles**: segmentados (radios), interruptores para roles, `data-autosubmit` en selects e inputs; el botón de enviar queda como respaldo sin JS (`.js-hide`).
- Sin atributos `style` (la CSP solo permite `style-src 'self'`).
- **Para todo el mundo** (D-89): letra base de 17 px, botones grandes donde se responde, "Guardado ✓" tras cada cambio y sin dobles envíos.
