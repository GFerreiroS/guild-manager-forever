# 02 · Dominio

## Glosario

| Término | Significado |
|---|---|
| **Usuario** | Una persona con cuenta en la aplicación (nombre de usuario y contraseña; puede vincular cuentas externas como Battle.net si hay un plugin que las ofrezca). Un oficial aprueba su registro. Puede tener varios personajes. |
| **Personaje (pj)** | Un personaje de la guild, identificado por `región + nombre + apellido` y, cuando se conoce, por el `id` de su perfil de Blizzard. Puede estar reclamado por un usuario o no. |
| **Reclamar** | Vincular un personaje a un usuario. Automático si la cuenta de Battle.net lo lista; si no, lo aprueba un oficial. |
| **Roster** | Un grupo con nombre y tamaño (10, 20 o 40). No está ligado a ninguna raid concreta. |
| **Pertenencia** | Que un personaje esté en un roster. Lleva su cargo (RL, oficial, miembro) y los roles que puede hacer en ese roster. |
| **RL** | Raid líder: el capitán del roster. Uno por roster como máximo. |
| **Oficial de roster** | Ayuda al RL en la gestión de ese roster. |
| **GM / oficial de guild** | Cargos que salen del rango en la hermandad. |
| **Desarrollador** | Rol de usuario con todos los permisos, asignado en la configuración del servidor. |
| **Instancia** | Una raid del juego (Barrow Deeps, Hyjal Summit, Onyxia…), con su tamaño, sus bosses y su reset. |
| **Grupo de lockout** | Instancias que comparten lockout (si Blizzard lo hace así). |
| **Periodo** | El intervalo entre dos resets de una instancia. |
| **Lockout** | Que un pj haya matado algún boss de una instancia en el periodo actual. |
| **Evento** | Una raid concreta de un roster: fecha, hora, instancia (opcional) y estado. |
| **Serie** | Regla de un evento recurrente ("miércoles a las 22:00"). Genera eventos con antelación. |
| **Sign-up** | La respuesta de un pj a un evento: estado, rol y comentario. |
| **Voluntario** | Un pj que no es del roster y se ofrece para un evento. |
| **Convocatoria** | Quién entra en un evento concreto y con qué rol. La monta quien convoca. |
| **Préstamo** | Un pj de fuera del roster en la convocatoria. |
| **Concesión** | Lo que el GM permite a un plugin: leer y, por cada escritura, "directo" o "nada" (D-86). |

## Reglas

Estas reglas también están en el skill `raidmgr-invariantes`. Si cambias una, cambia las dos y `docs/01-decisiones.md`.

### Pertenencias

1. Un personaje tiene como máximo **una pertenencia activa por tamaño** de roster. Puede estar a la vez en uno de 10, uno de 20 y uno de 40.
2. Cada roster tiene **como máximo un RL** activo. Un roster sin RL es válido (puesto vacante) y avisa al GM.
3. RL y oficial son **cargos del personaje dentro de una pertenencia**, nunca del usuario. Un jugador puede ser RL de un roster con un pj y oficial de otro con otro pj.
4. Todos son **miembros**: no hay titulares ni suplentes.
5. Los **roles posibles** (tank, heal, dps) se marcan **por pertenencia**. Al menos uno.
6. Cada roster tiene **mínimos de tanks y heals** configurables (pueden ser 0).
7. Los tamaños permitidos se configuran (por defecto 10, 20 y 40). Cambiar el tamaño de un roster con miembros no está permitido: se archiva y se crea otro.

### Eventos y sign-ups

8. Cada evento pertenece a un roster. La instancia es opcional, pero sin ella no se pueden validar préstamos.
9. Sign-up: `sí | no | tarde | tentative | bench`, rol (obligatorio salvo con "no") y comentario opcional (máx. 500 caracteres). Uno por personaje y evento.
10. Solo un personaje **reclamado** puede apuntarse. Un pj sin reclamar puede estar en rosters y convocatorias.
11. Un pj que no es del roster puede **ofrecerse como voluntario**: es un sign-up de tipo voluntario, que aparece en una lista aparte.
12. Los choques de horario entre rosters no se comprueban.

### Convocatoria y préstamos

13. Pueden convocar: RL del roster, oficiales del roster, oficiales de guild, GM y desarrollador.
14. La convocatoria no puede tener más personajes que el tamaño del roster.
15. Se avisa si no cumple los mínimos de tanks y heals. *(Pendiente: ¿bloquea la publicación o solo avisa? Ver `09-riesgos-y-preguntas.md`.)*
16. **Préstamo:** solo si el personaje **no tiene ningún boss muerto** de esa instancia (o de su grupo de lockout) en el periodo actual. Se comprueba al ofrecerse y al entrar en la convocatoria.
17. El prestado recibe un aviso y puede rechazar. Mientras no responde, su plaza figura como pendiente.
18. Después de la raid, quien convoca marca la asistencia: presente, tarde, ausente sin avisar o excusado.

### Instancias y lockouts

19. Cada instancia tiene su periodo de reset y un instante de referencia. Nunca se codifica "el miércoles".
20. Los lockouts llegan de plugins (Warcraft Logs, addon) o a mano. Si alguien mata bosses sin loguear, es su responsabilidad avisar.

### Tiempo

21. Una sola zona horaria (IANA, por ejemplo `Europe/Madrid`), la que fija el GM. Todo se guarda en UTC y se muestra en esa zona.

### Historial y auditoría

22. Nada se borra: las bajas se cierran con fecha o estado.
23. Toda escritura deja una fila en la auditoría con quién, qué, antes y después. La auditoría no se puede modificar.
24. Si un pj sale de la guild, se cierran sus pertenencias y se retiran sus sign-ups futuros; el historial queda.

## Permisos

### Roles

- **Miembro:** cualquier usuario con al menos un pj reclamado en la guild.
- **Oficial de roster / RL:** por el cargo de alguno de sus pjs en ese roster. Solo aplica a ese roster.
- **Oficial de guild / GM:** por el rango en la guild de alguno de sus pjs (mapeo de rangos configurable).
- **Desarrollador:** lista de nombres de usuario en la configuración del servidor. Todos los permisos, pero no puede saltarse las reglas del dominio.

### Matriz

✅ = puede · — = no puede · **P** = propuesta pendiente de confirmar

| Acción | Miembro | Of. roster | RL | Of. guild | GM | Dev |
|---|---|---|---|---|---|---|
| Reclamar sus personajes | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Apuntarse con su pj / ofrecerse como voluntario | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Crear y archivar rosters | — | — | — | ✅ | ✅ | ✅ |
| Nombrar o cambiar el RL | — | — | — | ✅ **P** | ✅ **P** | ✅ |
| Nombrar oficiales del roster | — | — | ✅ **P** | ✅ **P** | ✅ **P** | ✅ |
| Añadir y quitar miembros | — | ✅ **P** | ✅ **P** | ✅ **P** | ✅ **P** | ✅ |
| Configurar mínimos de tanks/heals | — | — | ✅ **P** | ✅ **P** | ✅ **P** | ✅ |
| Horario y eventos del roster | — | — | ✅ | ✅ (en su defecto) | ✅ | ✅ |
| Montar y publicar la convocatoria, préstamos | — | ✅ | ✅ | ✅ | ✅ | ✅ |
| Marcar asistencia | — | ✅ **P** | ✅ **P** | ✅ **P** | ✅ **P** | ✅ |
| Aprobar reclamos manuales de pjs | — | — | — | ✅ **P** | ✅ **P** | ✅ |
| Alta manual de pjs (sin API) | — | — | — | ✅ **P** | ✅ **P** | ✅ |
| Activar y configurar un plugin en su roster | — | — | ✅ **P** | ✅ **P** | ✅ **P** | ✅ |
| Conceder permisos a plugins y configuración global | — | — | — | — | ✅ | ✅ |
| Instalar plugins desde el marketplace (futuro) | — | — | — | — | ✅ | ✅ |
| Zona horaria, idioma por defecto, mapeo de rangos, instancias | — | — | — | — | ✅ | ✅ |
| Ver auditoría | — | — | del roster **P** | ✅ **P** | ✅ | ✅ |
| "Ver como" (solo lectura, hacia permisos ≤ los suyos) | — | — | — | ✅ | ✅ | ✅ (a cualquiera) |
| Aprobar cuentas nuevas | — | — | — | ✅ **P** | ✅ **P** | ✅ |
| Ver quién es desarrollador | — | — | — | — | ✅ | ✅ |
| Exportar o borrar sus propios datos | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

**Configurable (D-93).** La matriz de arriba es el valor **por defecto**. El GM la cambia en Administración → Permisos por **rango de la guild** (cada rango parte de los valores de su rol: miembro u oficial) y para los cargos **RL** y **oficial de roster**, que solo valen en su roster y se suman a los del rango. Va por áreas con «ver» y «editar»: apuntarse, personajes de la guild (ver = pestaña Guild), cuentas nuevas, crear rosters, ajustes del roster, miembros, horario (por rango solo en rosters sin RL), convocatoria, asistencia (ver = porcentajes), lockouts, auditoría y ver como. Fijo, sin interruptor: el GM y el desarrollador lo pueden todo; plugins, ajustes de la guild (rangos y permisos incluidos) y la lista de desarrolladores son solo del GM; reclamar los propios pjs y sus datos, siempre. Un usuario con varios pjs suma los permisos de todos sus rangos. "Ver como" compara lo que puede cada uno, área por área, roster por roster y plugin por plugin.

**Plugins (D-94).** Aparte, por cada plugin instalado y por rango: «ver» sus paneles y «usar» sus botones. Por defecto, todos; el GM siempre.

Los permisos se calculan en **un único módulo** del servidor y se comprueban en cada petición. La web solo oculta lo que no puedes hacer; la seguridad la pone el servidor.

## Flujos

### Primer acceso y reclamo de personajes

1. El usuario se registra (nombre y contraseña, o con un login externo de un plugin) y un oficial de guild, el GM o un desarrollador aprueba la cuenta. Los desarrolladores de la configuración no esperan aprobación.
2. *(Propuesta D-72, plugin `blizzard-forever`)* Al entrar con Battle.net, el plugin pide a la API de cuenta los pjs del usuario en Forever. Los que están en la guild se reclaman solos (`método = bnet`).
3. Para un pj que no aparece (por ejemplo, de menos de nivel 10 o sin logout desde que se creó), el usuario lo solicita y un oficial lo aprueba (`método = oficial`).

### Crear un roster

1. Un oficial de guild o el GM crea el roster: nombre, tamaño, mínimos.
2. Nombra al RL y añade miembros. El sistema impide meter un pj que ya está en otro roster del mismo tamaño y lo explica.

### Semana de raid

1. El RL crea una serie ("miércoles 22:00, Hyjal Summit"). Se generan los eventos de las próximas semanas.
2. Los miembros se apuntan con estado, rol y, si quieren, comentario. Los voluntarios de otros rosters se ofrecen.
3. Quien convoca arrastra pjs a la convocatoria. Ve en tiempo real los sign-ups nuevos, los mínimos y los avisos de lockout.
4. Si falta gente, añade un préstamo. El prestado recibe aviso y puede rechazar.
5. Publica la convocatoria: se notifica a los convocados (en la web y, con el plugin, en Discord).
6. Después de la raid marca la asistencia.

### Préstamo

1. Quien convoca busca un pj de fuera (o elige de la lista de voluntarios).
2. El sistema comprueba el lockout de la instancia del evento (y de su grupo).
3. Entra como "pendiente"; el prestado acepta o rechaza.

### Ver como

1. Un desarrollador, GM u oficial de guild elige "ver como" y un usuario con permisos iguales o menores.
2. La web muestra un banner fijo "Viendo como X" y un botón para salir.
3. Cualquier escritura se rechaza en el servidor. Los secretos siguen ocultos. Queda en la auditoría.
