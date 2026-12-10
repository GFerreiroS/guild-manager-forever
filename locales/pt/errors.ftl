## Erros do domínio
err-internal = Erro interno. Se voltar a acontecer, avisa um oficial.
err-login = Tens de iniciar sessão.
err-invalid-value = Valor inválido em { $field }: { $value }
err-required = { $field } é obrigatório.
err-too-long = { $field } é demasiado longo (máx. { $max }).
err-not-found = Não existe ou já não está disponível.
err-forbidden = Não tens permissão para fazer isto.
err-view-as-read-only = Estás no modo «ver como»: só leitura.
err-character-exists = Já existe um personagem com esse nome e apelido.
err-character-not-claimed = O personagem não está reclamado.
err-character-already-claimed = O personagem já está reclamado.
err-not-your-character = Esse personagem não é teu.
err-character-left-guild = O personagem já não está na guilda.
err-size-not-allowed = Tamanho de roster não permitido: { $size }.
err-roster-name-taken = Já existe um roster com esse nome.
err-minimums-exceed-size = Os mínimos de tanques e curandeiros ultrapassam o tamanho.
err-roster-archived = O roster está arquivado.
err-roster-size-locked = Um roster com membros não pode mudar de tamanho.
err-already-in-roster-of-size = O personagem já está em «{ $roster }», que tem o mesmo tamanho.
err-already-member = O personagem já é membro deste roster.
err-leader-taken = O roster já tem RL.
err-no-roles = Escolhe pelo menos uma função possível.
err-not-member = O personagem não é membro deste roster.
err-event-closed = O evento está cancelado ou concluído.
err-role-required = Escolhe uma função (exceto se responderes «não»).
err-role-not-allowed = Essa função não está entre as funções possíveis do personagem neste roster.
err-volunteer-cannot-decline = Um voluntário não responde «não»: retira-te em vez disso.
err-member-cannot-volunteer = És membro do roster: responde normalmente.
err-unknown-timezone = Fuso horário desconhecido: { $tz }.
err-invalid-datetime = Data ou hora inválida.
err-lineup-full = A convocatória está completa ({ $size }).
err-already-in-lineup = O personagem já está na convocatória.
err-not-in-lineup = O personagem não está na convocatória.
err-has-lockout = O personagem já está salvo nesta instância.
err-loan-needs-instance = O evento não tem instância: não é possível verificar empréstimos.
err-loan-already-answered = O empréstimo já tem resposta.
err-not-a-loan = Não é um empréstimo.
err-attendance-too-early = A presença marca-se quando o raid já começou.
err-plugin-unavailable = O plugin não está disponível.
err-plugin-failed = O plugin falhou. Consulta os seus registos.
err-bad-username = Nome de utilizador inválido: de 3 a 32 caracteres, letras, dígitos e _ - . #
err-username-taken = Esse nome de utilizador já existe.
err-weak-password = A palavra-passe deve ter pelo menos { $min } caracteres.
err-invalid-credentials = Utilizador ou palavra-passe incorretos.
err-account-pending = A tua conta está à espera de aprovação.
err-account-inactive = Esta conta não está ativa.
err-identity-taken = Essa conta externa já está ligada (a ti com outra, ou a outro utilizador).
err-login-expired = O início de sessão expirou ou já foi usado. Tenta de novo.
err-too-many-attempts = Demasiadas tentativas falhadas. Espera uns minutos.
err-password-mismatch = As palavras-passe não coincidem.
err-last-login-method = É a tua única forma de entrar: cria primeiro uma palavra-passe no teu perfil.

## Avisos da convocatória
warn-missing-tanks = Faltam tanques: { $have } de { $need }.
warn-missing-heals = Faltam curandeiros: { $have } de { $need }.
warn-loan-pending = Empréstimo sem resposta: { $name }.
warn-loan-declined = Empréstimo recusado: { $name }.

## Notificações
notif-claim-approved = Reclamação aprovada: { $character } é teu.
notif-claim-rejected = Reclamação recusada: { $character }.
notif-roster-leader-vacant = O roster { $roster } ficou sem RL.
notif-event-cancelled = O raid de { $roster } de { $starts_at } foi cancelado.
notif-event-moved = O raid de { $roster } mudou: agora a { $starts_at }.
notif-loan-request = Pedem { $character } emprestado para { $roster } a { $starts_at }.
notif-lineup-published = Convocatória publicada: { $roster }, { $starts_at }.
notif-plugin-disabled = O plugin { $plugin } foi desativado após falhas repetidas.

## Recuperar la contraseña (D-98)
err-bad-email = O e-mail não é válido.
err-email-taken = Esse e-mail já é usado por outra conta.
err-reset-link-expired = A ligação expirou ou já foi usada. Pede outra.
err-marketplace-url = URL inválido: usa https://… ou git@host:caminho, sem utilizador nem palavra-passe.
err-marketplace-exists = Esse marketplace já foi adicionado.
err-plugin-install = Não foi possível instalar o plugin (vê o registo do servidor).
