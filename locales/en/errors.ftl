## Domain errors
err-internal = Internal error. If it happens again, tell an officer.
err-login = You need to log in.
err-invalid-value = Invalid value in { $field }: { $value }
err-required = { $field } is required.
err-too-long = { $field } is too long (max { $max }).
err-not-found = It doesn't exist or is no longer available.
err-forbidden = You don't have permission to do this.
err-view-as-read-only = You are in "view as" mode: read-only.
err-character-exists = A character with that name and surname already exists.
err-character-not-claimed = The character is not claimed.
err-character-already-claimed = The character is already claimed.
err-not-your-character = That character is not yours.
err-character-left-guild = The character is no longer in the guild.
err-size-not-allowed = Roster size not allowed: { $size }.
err-roster-name-taken = A roster with that name already exists.
err-minimums-exceed-size = The tank and healer minimums exceed the size.
err-roster-archived = The roster is archived.
err-roster-size-locked = A roster with members can't change size.
err-already-in-roster-of-size = The character is already in "{ $roster }", which has the same size.
err-already-member = The character is already a member of this roster.
err-leader-taken = The roster already has an RL.
err-no-roles = Pick at least one possible role.
err-not-member = The character is not a member of this roster.
err-event-closed = The event is cancelled or finished.
err-role-required = Pick a role (unless you answer "no").
err-role-not-allowed = That role is not one of the character's possible roles in this roster.
err-volunteer-cannot-decline = A volunteer doesn't answer "no": withdraw instead.
err-member-cannot-volunteer = You are a member of the roster: answer normally.
err-unknown-timezone = Unknown time zone: { $tz }.
err-invalid-datetime = Invalid date or time.
err-lineup-full = The lineup is full ({ $size }).
err-already-in-lineup = The character is already in the lineup.
err-not-in-lineup = The character is not in the lineup.
err-has-lockout = The character is locked to this instance.
err-loan-needs-instance = The event has no instance: loans can't be checked.
err-loan-already-answered = The loan has already been answered.
err-not-a-loan = It's not a loan.
err-attendance-too-early = Attendance is marked once the raid has started.
err-plugin-unavailable = The plugin is not available.
err-plugin-failed = The plugin failed. Check its logs.
err-bad-username = Invalid username: 3 to 32 characters, letters, digits and _ - . #
err-username-taken = That username already exists.
err-weak-password = The password must be at least { $min } characters long.
err-invalid-credentials = Wrong username or password.
err-account-pending = Your account is awaiting approval.
err-account-inactive = This account is not active.
err-identity-taken = That external account is already linked (to you with another one, or to another user).
err-login-expired = The login expired or was already used. Please try again.
err-too-many-attempts = Too many failed attempts. Wait a few minutes.
err-password-mismatch = The passwords do not match.
err-last-login-method = It is your only way to log in: create a password in your profile first.

## Lineup warnings
warn-missing-tanks = Missing tanks: { $have } of { $need }.
warn-missing-heals = Missing healers: { $have } of { $need }.
warn-loan-pending = Loan not answered: { $name }.
warn-loan-declined = Loan declined: { $name }.

## Notifications
notif-claim-approved = Claim approved: { $character } is yours.
notif-claim-rejected = Claim rejected: { $character }.
notif-roster-leader-vacant = Roster { $roster } has no RL.
notif-event-cancelled = The { $roster } raid on { $starts_at } was cancelled.
notif-event-moved = The { $roster } raid changed: now on { $starts_at }.
notif-loan-request = { $character } is requested on loan for { $roster } on { $starts_at }.
notif-lineup-published = Lineup published: { $roster }, { $starts_at }.
notif-plugin-disabled = Plugin { $plugin } was disabled after repeated failures.

## Recuperar la contraseña (D-98)
err-bad-email = That email isn't valid.
err-email-taken = Another account already uses that email.
err-reset-link-expired = The link has expired or was already used. Ask for another one.
err-marketplace-url = Invalid URL: use https://… or git@host:path, without user or password.
err-marketplace-exists = That marketplace is already added.
err-plugin-install = Could not install the plugin (see the server log).
