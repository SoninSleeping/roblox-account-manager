# Segurança

Este app é um organizador local de contas de Roblox. Princípios:

- **Nunca** guarda senha ou token de autenticação, não lê nem extrai
  cookies de sessão e não faz login automático. O Edge/Chrome guarda
  cookies normalmente em perfis isolados por conta; o gerenciador só
  inicia o navegador e não acessa o conteúdo desses perfis.
- Só usa **dados públicos** (username, display name, user ID e avatar)
  das APIs oficiais `users.roblox.com` e `thumbnails.roblox.com`,
  com hosts fixos no código e timeout.
- Não abre várias instâncias do cliente, não injeta código, não limita
  RAM/CPU de processo nenhum. Monitoramento de RAM/CPU é só leitura;
  fechar o cliente só atinge o executável oficial exato (`RobloxPlayerBeta.exe`).
- Dados ficam só neste PC (`accounts.json` e `account-browser-profiles/` na pasta de dados do app,
  escrita atômica com cópia `.bak`). O backup exportado é criptografado
  com senha escolhida pelo usuário (Argon2id + XChaCha20-Poly1305);
  a senha nunca é salva.
- Frontend com CSP restritiva (imagens só do CDN oficial `rbxcdn.com`,
  sem script/style inline e sem `unsafe-inline`), renderização só com
  `textContent`/`createElement`, e toda entrada validada de novo no
  Rust (username, tamanhos, URL do avatar, limites). URLs abertas fora
  do app passam por whitelist (`roblox://` e `https://*.roblox.com`).
  Regras permanentes em `docs/SEGURANCA-BLUEPRINT.md`; última
  auditoria em `docs/AUDITORIA-2026-12-15.md`.
- Dependências acompanhadas via Dependabot (cargo, npm, Actions),
  com revisão manual antes de qualquer atualização.

## Reportar um problema

Achou uma falha de segurança? Abra uma issue neste repositório
descrevendo o problema (sem incluir senhas, cookies ou dados de
conta de ninguém). Não publique detalhes exploráveis antes da correção.
