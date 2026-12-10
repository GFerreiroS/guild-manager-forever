## Fehler des Fachbereichs
err-internal = Interner Fehler. Wenn es wieder passiert, sag einem Offizier Bescheid.
err-login = Du musst dich anmelden.
err-invalid-value = Ungültiger Wert in { $field }: { $value }
err-required = { $field } ist erforderlich.
err-too-long = { $field } ist zu lang (max. { $max }).
err-not-found = Existiert nicht oder ist nicht mehr verfügbar.
err-forbidden = Dafür hast du keine Berechtigung.
err-view-as-read-only = Du bist im Modus „Ansehen als“: nur lesen.
err-character-exists = Es gibt bereits einen Charakter mit diesem Namen und Nachnamen.
err-character-not-claimed = Der Charakter ist nicht beansprucht.
err-character-already-claimed = Der Charakter ist bereits beansprucht.
err-not-your-character = Dieser Charakter gehört nicht dir.
err-character-left-guild = Der Charakter ist nicht mehr in der Gilde.
err-size-not-allowed = Rostergröße nicht erlaubt: { $size }.
err-roster-name-taken = Es gibt bereits einen Roster mit diesem Namen.
err-minimums-exceed-size = Die Mindestzahl an Tanks und Heilern übersteigt die Größe.
err-roster-archived = Der Roster ist archiviert.
err-roster-size-locked = Ein Roster mit Mitgliedern kann seine Größe nicht ändern.
err-already-in-roster-of-size = Der Charakter ist bereits in „{ $roster }“, das dieselbe Größe hat.
err-already-member = Der Charakter ist bereits Mitglied dieses Rosters.
err-leader-taken = Der Roster hat bereits einen RL.
err-no-roles = Wähle mindestens eine mögliche Rolle.
err-not-member = Der Charakter ist kein Mitglied dieses Rosters.
err-event-closed = Der Termin ist abgesagt oder beendet.
err-role-required = Wähle eine Rolle (außer du antwortest mit „Nein“).
err-role-not-allowed = Diese Rolle gehört nicht zu den möglichen Rollen des Charakters in diesem Roster.
err-volunteer-cannot-decline = Freiwillige antworten nicht mit „Nein“: zieh dich stattdessen zurück.
err-member-cannot-volunteer = Du bist Mitglied des Rosters: antworte ganz normal.
err-unknown-timezone = Unbekannte Zeitzone: { $tz }.
err-invalid-datetime = Ungültiges Datum oder ungültige Uhrzeit.
err-lineup-full = Die Aufstellung ist voll ({ $size }).
err-already-in-lineup = Der Charakter ist bereits in der Aufstellung.
err-not-in-lineup = Der Charakter ist nicht in der Aufstellung.
err-has-lockout = Der Charakter hat eine ID für diese Instanz.
err-loan-needs-instance = Der Termin hat keine Instanz: Ausleihen können nicht geprüft werden.
err-loan-already-answered = Die Ausleihe wurde bereits beantwortet.
err-not-a-loan = Das ist keine Ausleihe.
err-attendance-too-early = Die Anwesenheit wird eingetragen, sobald der Raid begonnen hat.
err-plugin-unavailable = Das Plugin ist nicht verfügbar.
err-plugin-failed = Das Plugin ist fehlgeschlagen. Sieh dir seine Logs an.
err-bad-username = Ungültiger Benutzername: 3 bis 32 Zeichen, Buchstaben, Ziffern und _ - . #
err-username-taken = Dieser Benutzername existiert bereits.
err-weak-password = Das Passwort muss mindestens { $min } Zeichen lang sein.
err-invalid-credentials = Benutzername oder Passwort falsch.
err-account-pending = Dein Konto wartet auf Freigabe.
err-account-inactive = Dieses Konto ist nicht aktiv.
err-identity-taken = Dieses externe Konto ist bereits verknüpft (mit dir über ein anderes oder mit einem anderen Benutzer).
err-login-expired = Die Anmeldung ist abgelaufen oder wurde schon verwendet. Versuch es noch einmal.
err-too-many-attempts = Zu viele Fehlversuche. Warte ein paar Minuten.
err-password-mismatch = Die Passwörter stimmen nicht überein.
err-last-login-method = Das ist deine einzige Anmeldemöglichkeit: lege zuerst in deinem Profil ein Passwort an.

## Hinweise zur Aufstellung
warn-missing-tanks = Es fehlen Tanks: { $have } von { $need }.
warn-missing-heals = Es fehlen Heiler: { $have } von { $need }.
warn-loan-pending = Ausleihe unbeantwortet: { $name }.
warn-loan-declined = Ausleihe abgelehnt: { $name }.

## Benachrichtigungen
notif-claim-approved = Anspruch bestätigt: { $character } gehört dir.
notif-claim-rejected = Anspruch abgelehnt: { $character }.
notif-roster-leader-vacant = Der Roster { $roster } hat keinen RL.
notif-event-cancelled = Der Raid von { $roster } am { $starts_at } wurde abgesagt.
notif-event-moved = Der Raid von { $roster } wurde geändert: jetzt am { $starts_at }.
notif-loan-request = { $character } wird für { $roster } am { $starts_at } ausgeliehen.
notif-lineup-published = Aufstellung veröffentlicht: { $roster }, { $starts_at }.
notif-plugin-disabled = Das Plugin { $plugin } wurde nach wiederholten Fehlern deaktiviert.

## Recuperar la contraseña (D-98)
err-bad-email = Die E-Mail ist ungültig.
err-email-taken = Diese E-Mail wird schon von einem anderen Konto verwendet.
err-reset-link-expired = Der Link ist abgelaufen oder wurde schon benutzt. Fordere einen neuen an.
err-marketplace-url = Ungültige URL: verwende https://… oder git@host:pfad, ohne Benutzer oder Passwort.
err-marketplace-exists = Dieser Marktplatz ist bereits hinzugefügt.
err-plugin-install = Das Plugin konnte nicht installiert werden (siehe Server-Log).
