## Erreurs du domaine
err-internal = Erreur interne. Si ça se reproduit, préviens un officier.
err-login = Tu dois te connecter.
err-invalid-value = Valeur non valide dans { $field } : { $value }
err-required = { $field } est obligatoire.
err-too-long = { $field } est trop long (max. { $max }).
err-not-found = N'existe pas ou n'est plus disponible.
err-forbidden = Tu n'as pas la permission de faire ça.
err-view-as-read-only = Tu es en mode « voir en tant que » : lecture seule.
err-character-exists = Un personnage avec ce nom et ce nom de famille existe déjà.
err-character-not-claimed = Le personnage n'est pas réclamé.
err-character-already-claimed = Le personnage est déjà réclamé.
err-not-your-character = Ce personnage n'est pas à toi.
err-character-left-guild = Le personnage n'est plus dans la guilde.
err-size-not-allowed = Taille de roster non autorisée : { $size }.
err-roster-name-taken = Un roster porte déjà ce nom.
err-minimums-exceed-size = Les minimums de tanks et de soigneurs dépassent la taille.
err-roster-archived = Le roster est archivé.
err-roster-size-locked = Un roster avec des membres ne peut pas changer de taille.
err-already-in-roster-of-size = Le personnage est déjà dans « { $roster } », qui a la même taille.
err-already-member = Le personnage est déjà membre de ce roster.
err-leader-taken = Le roster a déjà un RL.
err-no-roles = Choisis au moins un rôle possible.
err-not-member = Le personnage n'est pas membre de ce roster.
err-event-closed = L'événement est annulé ou terminé.
err-role-required = Choisis un rôle (sauf si tu réponds « non »).
err-role-not-allowed = Ce rôle ne fait pas partie des rôles possibles du personnage dans ce roster.
err-volunteer-cannot-decline = Un volontaire ne répond pas « non » : retire-toi plutôt.
err-member-cannot-volunteer = Tu es membre du roster : réponds normalement.
err-unknown-timezone = Fuseau horaire inconnu : { $tz }.
err-invalid-datetime = Date ou heure non valide.
err-lineup-full = La composition est complète ({ $size }).
err-already-in-lineup = Le personnage est déjà dans la composition.
err-not-in-lineup = Le personnage n'est pas dans la composition.
err-has-lockout = Le personnage est déjà sauvegardé dans cette instance.
err-loan-needs-instance = L'événement n'a pas d'instance : impossible de vérifier les prêts.
err-loan-already-answered = Le prêt a déjà reçu une réponse.
err-not-a-loan = Ce n'est pas un prêt.
err-attendance-too-early = La présence se note une fois le raid commencé.
err-plugin-unavailable = Le plugin n'est pas disponible.
err-plugin-failed = Le plugin a échoué. Consulte ses journaux.
err-bad-username = Nom d'utilisateur non valide : 3 à 32 caractères, lettres, chiffres et _ - . #
err-username-taken = Ce nom d'utilisateur existe déjà.
err-weak-password = Le mot de passe doit contenir au moins { $min } caractères.
err-invalid-credentials = Nom d'utilisateur ou mot de passe incorrect.
err-account-pending = Ton compte attend d'être validé.
err-account-inactive = Ce compte n'est pas actif.
err-identity-taken = Ce compte externe est déjà lié (à toi via un autre, ou à un autre utilisateur).
err-login-expired = La connexion a expiré ou a déjà été utilisée. Réessaie.
err-too-many-attempts = Trop de tentatives échouées. Attends quelques minutes.
err-password-mismatch = Les mots de passe ne correspondent pas.
err-last-login-method = C'est ton seul moyen de connexion : crée d'abord un mot de passe dans ton profil.

## Avertissements de composition
warn-missing-tanks = Il manque des tanks : { $have } sur { $need }.
warn-missing-heals = Il manque des soigneurs : { $have } sur { $need }.
warn-loan-pending = Prêt sans réponse : { $name }.
warn-loan-declined = Prêt refusé : { $name }.

## Notifications
notif-claim-approved = Réclamation validée : { $character } est à toi.
notif-claim-rejected = Réclamation refusée : { $character }.
notif-roster-leader-vacant = Le roster { $roster } n'a pas de RL.
notif-event-cancelled = Le raid de { $roster } du { $starts_at } a été annulé.
notif-event-moved = Le raid de { $roster } a changé : maintenant le { $starts_at }.
notif-loan-request = { $character } est demandé en prêt pour { $roster } le { $starts_at }.
notif-lineup-published = Composition publiée : { $roster }, { $starts_at }.
notif-plugin-disabled = Le plugin { $plugin } a été désactivé après des échecs répétés.

## Recuperar la contraseña (D-98)
err-bad-email = L'e-mail n'est pas valide.
err-email-taken = Cet e-mail est déjà utilisé par un autre compte.
err-reset-link-expired = Le lien a expiré ou a déjà été utilisé. Demandes-en un autre.
err-marketplace-url = URL invalide : utilise https://… ou git@hôte:chemin, sans utilisateur ni mot de passe.
err-marketplace-exists = Ce marketplace est déjà ajouté.
err-plugin-install = Impossible d’installer le plugin (voir le journal du serveur).
