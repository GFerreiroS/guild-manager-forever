## Errori del dominio
err-internal = Errore interno. Se succede di nuovo, avvisa un ufficiale.
err-login = Devi accedere.
err-invalid-value = Valore non valido in { $field }: { $value }
err-required = { $field } è obbligatorio.
err-too-long = { $field } è troppo lungo (max { $max }).
err-not-found = Non esiste o non è più disponibile.
err-forbidden = Non hai il permesso di farlo.
err-view-as-read-only = Sei in modalità «vedi come»: sola lettura.
err-character-exists = Esiste già un personaggio con questo nome e cognome.
err-character-not-claimed = Il personaggio non è rivendicato.
err-character-already-claimed = Il personaggio è già rivendicato.
err-not-your-character = Questo personaggio non è tuo.
err-character-left-guild = Il personaggio non è più nella gilda.
err-size-not-allowed = Dimensione del roster non consentita: { $size }.
err-roster-name-taken = Esiste già un roster con questo nome.
err-minimums-exceed-size = I minimi di tank e guaritori superano la dimensione.
err-roster-archived = Il roster è archiviato.
err-roster-size-locked = Un roster con membri non può cambiare dimensione.
err-already-in-roster-of-size = Il personaggio è già in «{ $roster }», che ha la stessa dimensione.
err-already-member = Il personaggio è già membro di questo roster.
err-leader-taken = Il roster ha già un RL.
err-no-roles = Scegli almeno un ruolo possibile.
err-not-member = Il personaggio non è membro di questo roster.
err-event-closed = L'evento è annullato o concluso.
err-role-required = Scegli un ruolo (a meno che tu non risponda «no»).
err-role-not-allowed = Questo ruolo non è tra i ruoli possibili del personaggio in questo roster.
err-volunteer-cannot-decline = Un volontario non risponde «no»: ritirati invece.
err-member-cannot-volunteer = Sei membro del roster: rispondi normalmente.
err-unknown-timezone = Fuso orario sconosciuto: { $tz }.
err-invalid-datetime = Data o ora non valida.
err-lineup-full = La formazione è completa ({ $size }).
err-already-in-lineup = Il personaggio è già nella formazione.
err-not-in-lineup = Il personaggio non è nella formazione.
err-has-lockout = Il personaggio è già salvato in questa istanza.
err-loan-needs-instance = L'evento non ha un'istanza: non si possono verificare i prestiti.
err-loan-already-answered = Il prestito ha già una risposta.
err-not-a-loan = Non è un prestito.
err-attendance-too-early = La presenza si segna quando il raid è iniziato.
err-plugin-unavailable = Il plugin non è disponibile.
err-plugin-failed = Il plugin ha fallito. Controlla i suoi log.
err-bad-username = Nome utente non valido: da 3 a 32 caratteri, lettere, cifre e _ - . #
err-username-taken = Questo nome utente esiste già.
err-weak-password = La password deve avere almeno { $min } caratteri.
err-invalid-credentials = Nome utente o password errati.
err-account-pending = Il tuo account è in attesa di approvazione.
err-account-inactive = Questo account non è attivo.
err-identity-taken = Questo account esterno è già collegato (a te con un altro, o a un altro utente).
err-login-expired = L'accesso è scaduto o è già stato usato. Riprova.
err-too-many-attempts = Troppi tentativi falliti. Aspetta qualche minuto.
err-password-mismatch = Le password non coincidono.
err-last-login-method = È il tuo unico modo per accedere: crea prima una password nel tuo profilo.

## Avvisi della formazione
warn-missing-tanks = Mancano tank: { $have } su { $need }.
warn-missing-heals = Mancano guaritori: { $have } su { $need }.
warn-loan-pending = Prestito senza risposta: { $name }.
warn-loan-declined = Prestito rifiutato: { $name }.

## Notifiche
notif-claim-approved = Rivendicazione approvata: { $character } è tuo.
notif-claim-rejected = Rivendicazione rifiutata: { $character }.
notif-roster-leader-vacant = Il roster { $roster } non ha un RL.
notif-event-cancelled = Il raid di { $roster } del { $starts_at } è stato annullato.
notif-event-moved = Il raid di { $roster } è cambiato: ora il { $starts_at }.
notif-loan-request = { $character } è richiesto in prestito per { $roster } il { $starts_at }.
notif-lineup-published = Formazione pubblicata: { $roster }, { $starts_at }.
notif-plugin-disabled = Il plugin { $plugin } è stato disattivato dopo errori ripetuti.

## Recuperar la contraseña (D-98)
err-bad-email = L'email non è valida.
err-email-taken = Quell'email è già usata da un altro account.
err-reset-link-expired = Il link è scaduto o è già stato usato. Chiedine un altro.
err-marketplace-url = URL non valido: usa https://… o git@host:percorso, senza utente né password.
err-marketplace-exists = Questo marketplace è già stato aggiunto.
err-plugin-install = Impossibile installare il plugin (vedi il log del server).
