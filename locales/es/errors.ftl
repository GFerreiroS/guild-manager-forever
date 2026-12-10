## Errores del dominio
err-internal = Error interno. Si se repite, avisa a un oficial.
err-login = Tienes que entrar con tu cuenta.
err-invalid-value = Valor no válido en { $field }: { $value }
err-required = Falta { $field }.
err-too-long = { $field } es demasiado largo (máximo { $max }).
err-not-found = No existe o ya no está disponible.
err-forbidden = No tienes permiso para hacer esto.
err-view-as-read-only = Estás en «ver como»: solo lectura.
err-character-exists = Ya existe un personaje con ese nombre y apellido.
err-character-not-claimed = El personaje no está reclamado.
err-character-already-claimed = El personaje ya está reclamado.
err-not-your-character = Ese personaje no es tuyo.
err-character-left-guild = El personaje ya no está en la guild.
err-size-not-allowed = Tamaño de roster no permitido: { $size }.
err-roster-name-taken = Ya existe un roster con ese nombre.
err-minimums-exceed-size = Los mínimos de tanques y sanadores superan el tamaño.
err-roster-archived = El roster está archivado.
err-roster-size-locked = No se cambia el tamaño de un roster con miembros.
err-already-in-roster-of-size = El personaje ya está en «{ $roster }», del mismo tamaño.
err-already-member = El personaje ya es miembro de este roster.
err-leader-taken = El roster ya tiene RL.
err-no-roles = Marca al menos un rol posible.
err-not-member = El personaje no es miembro de este roster.
err-event-closed = El evento está cancelado o terminado.
err-role-required = Elige un rol (salvo si respondes «no»).
err-role-not-allowed = Ese rol no está entre los posibles del personaje en este roster.
err-volunteer-cannot-decline = Un voluntario no responde «no»: retírate de la lista.
err-member-cannot-volunteer = Eres miembro del roster: responde normalmente.
err-unknown-timezone = Zona horaria desconocida: { $tz }.
err-invalid-datetime = Fecha u hora no válida.
err-lineup-full = La convocatoria está completa ({ $size }).
err-already-in-lineup = El personaje ya está en la convocatoria.
err-not-in-lineup = El personaje no está en la convocatoria.
err-has-lockout = El personaje tiene lockout de esta instancia.
err-loan-needs-instance = El evento no tiene instancia: no se pueden comprobar los préstamos.
err-loan-already-answered = El préstamo ya está respondido.
err-not-a-loan = No es un préstamo.
err-attendance-too-early = La asistencia se marca cuando la raid ha empezado.
err-plugin-unavailable = El plugin no está disponible.
err-plugin-failed = El plugin ha fallado. Mira sus logs.
err-bad-username = Nombre de usuario no válido: de 3 a 32 caracteres, con letras, cifras y _ - . #
err-username-taken = Ese nombre de usuario ya existe.
err-weak-password = La contraseña debe tener al menos { $min } caracteres.
err-invalid-credentials = Usuario o contraseña incorrectos.
err-account-pending = Tu cuenta está pendiente de aprobación.
err-account-inactive = Esta cuenta no está activa.
err-identity-taken = Esa cuenta externa ya está vinculada (a ti con otra, o a otro usuario).
err-login-expired = El login ha caducado o ya se usó. Vuelve a intentarlo.
err-too-many-attempts = Demasiados intentos fallidos. Espera unos minutos.
err-password-mismatch = Las contraseñas no coinciden.
err-last-login-method = Es tu única forma de entrar: crea antes una contraseña en tu perfil.

## Avisos de la convocatoria
warn-missing-tanks = Faltan tanques: { $have } de { $need }.
warn-missing-heals = Faltan sanadores: { $have } de { $need }.
warn-loan-pending = Préstamo sin responder: { $name }.
warn-loan-declined = Préstamo rechazado: { $name }.

## Notificaciones
notif-claim-approved = Reclamo aprobado: { $character } ya es tuyo.
notif-claim-rejected = Reclamo rechazado: { $character }.
notif-roster-leader-vacant = El roster { $roster } se ha quedado sin RL.
notif-event-cancelled = Cancelada la raid de { $roster } del { $starts_at }.
notif-event-moved = Cambio en la raid de { $roster }: ahora el { $starts_at }.
notif-loan-request = Piden prestado a { $character } para { $roster } el { $starts_at }.
notif-lineup-published = Convocatoria publicada: { $roster }, { $starts_at }.
notif-plugin-disabled = El plugin { $plugin } se ha desactivado por fallos seguidos.

## Recuperar la contraseña (D-98)
err-bad-email = El correo no es válido.
err-email-taken = Ese correo ya lo usa otra cuenta.
err-reset-link-expired = El enlace ha caducado o ya se usó. Pide otro.
err-marketplace-url = La URL no es válida: usa https://… o git@host:ruta, sin usuario ni contraseña.
err-marketplace-exists = Ese marketplace ya está añadido.
err-plugin-install = No se pudo instalar el plugin (mira el log del servidor).
