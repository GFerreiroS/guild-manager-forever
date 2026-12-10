## Ошибки предметной области
err-internal = Внутренняя ошибка. Если повторится, сообщите офицеру.
err-login = Нужно войти.
err-invalid-value = Недопустимое значение в поле { $field }: { $value }
err-required = Поле { $field } обязательно.
err-too-long = Поле { $field } слишком длинное (макс. { $max }).
err-not-found = Не существует или больше недоступно.
err-forbidden = У вас нет прав на это.
err-view-as-read-only = Вы в режиме «смотреть как»: только чтение.
err-character-exists = Персонаж с таким именем и фамилией уже есть.
err-character-not-claimed = Персонаж не заявлен.
err-character-already-claimed = Персонаж уже заявлен.
err-not-your-character = Это не ваш персонаж.
err-character-left-guild = Персонажа больше нет в гильдии.
err-size-not-allowed = Недопустимый размер ростера: { $size }.
err-roster-name-taken = Ростер с таким названием уже есть.
err-minimums-exceed-size = Минимум танков и лекарей больше размера.
err-roster-archived = Ростер в архиве.
err-roster-size-locked = Нельзя менять размер ростера, в котором есть участники.
err-already-in-roster-of-size = Персонаж уже в «{ $roster }» того же размера.
err-already-member = Персонаж уже в этом ростере.
err-leader-taken = У ростера уже есть РЛ.
err-no-roles = Выберите хотя бы одну возможную роль.
err-not-member = Персонаж не состоит в этом ростере.
err-event-closed = Событие отменено или завершено.
err-role-required = Выберите роль (если не отвечаете «нет»).
err-role-not-allowed = Этой роли нет среди возможных ролей персонажа в этом ростере.
err-volunteer-cannot-decline = Доброволец не отвечает «нет»: просто отзовите заявку.
err-member-cannot-volunteer = Вы участник ростера: ответьте как обычно.
err-unknown-timezone = Неизвестный часовой пояс: { $tz }.
err-invalid-datetime = Неверная дата или время.
err-lineup-full = Состав заполнен ({ $size }).
err-already-in-lineup = Персонаж уже в составе.
err-not-in-lineup = Персонажа нет в составе.
err-has-lockout = Персонаж уже сохранён в этом подземелье.
err-loan-needs-instance = У события нет подземелья: заём проверить нельзя.
err-loan-already-answered = На заём уже ответили.
err-not-a-loan = Это не заём.
err-attendance-too-early = Посещаемость отмечается после начала рейда.
err-plugin-unavailable = Плагин недоступен.
err-plugin-failed = Плагин выдал ошибку. Проверьте его журнал.
err-bad-username = Недопустимое имя пользователя: от 3 до 32 символов, буквы, цифры и _ - . #
err-username-taken = Такое имя пользователя уже есть.
err-weak-password = Пароль должен быть не короче { $min } символов.
err-invalid-credentials = Неверное имя пользователя или пароль.
err-account-pending = Ваша учётная запись ждёт подтверждения.
err-account-inactive = Эта учётная запись не активна.
err-identity-taken = Эта внешняя учётная запись уже привязана (к вам другой записью или к другому пользователю).
err-login-expired = Вход истёк или уже использован. Попробуйте ещё раз.
err-too-many-attempts = Слишком много неудачных попыток. Подождите несколько минут.
err-password-mismatch = Пароли не совпадают.
err-last-login-method = Это ваш единственный способ входа: сначала создайте пароль в профиле.

## Предупреждения о составе
warn-missing-tanks = Не хватает танков: { $have } из { $need }.
warn-missing-heals = Не хватает лекарей: { $have } из { $need }.
warn-loan-pending = Заём без ответа: { $name }.
warn-loan-declined = Заём отклонён: { $name }.

## Уведомления
notif-claim-approved = Заявка подтверждена: { $character } теперь ваш.
notif-claim-rejected = Заявка отклонена: { $character }.
notif-roster-leader-vacant = У ростера { $roster } не осталось РЛ.
notif-event-cancelled = Рейд { $roster } на { $starts_at } отменён.
notif-event-moved = Рейд { $roster } перенесён: теперь { $starts_at }.
notif-loan-request = { $character } просят взаймы для { $roster } на { $starts_at }.
notif-lineup-published = Состав опубликован: { $roster }, { $starts_at }.
notif-plugin-disabled = Плагин { $plugin } отключён после повторяющихся ошибок.

## Recuperar la contraseña (D-98)
err-bad-email = Неверный адрес почты.
err-email-taken = Эта почта уже используется другим аккаунтом.
err-reset-link-expired = Ссылка устарела или уже использована. Запросите новую.
err-marketplace-url = Неверный URL: используйте https://… или git@хост:путь, без пользователя и пароля.
err-marketplace-exists = Этот маркетплейс уже добавлен.
err-plugin-install = Не удалось установить плагин (см. журнал сервера).
