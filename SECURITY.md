# Segurança

Este app é um organizador local de contas de Roblox. Princípios:

- **Nunca** guarda senha do Roblox, cookie de sessão (`.ROBLOSECURITY`)
  ou token de autenticação, e não faz login automático. O login é
  sempre na janela oficial do Roblox.
- Só usa **dados públicos** (username, display name, user ID e avatar)
  das APIs oficiais `users.roblox.com` e `thumbnails.roblox.com`,
  com hosts fixos no código e timeout.
- Não abre várias instâncias do cliente, não injeta código, não limita
  RAM/CPU de processo nenhum. Monitoramento de RAM/CPU é só leitura;
  fechar o cliente só atinge processos `RobloxPlayer`.
- Dados ficam só neste PC (`accounts.json` na pasta de dados do app,
  escrita atômica com cópia `.bak`). O backup exportado é criptografado
  com senha escolhida pelo usuário (Argon2id + XChaCha20-Poly1305);
  a senha nunca é salva.
- Frontend com CSP restritiva (imagens só do CDN oficial `rbxcdn.com`,
  sem script inline), texto do usuário sempre escapado, e toda entrada
  validada de novo no Rust (username, tamanhos, URL do avatar, limites).
- Dependências acompanhadas via Dependabot (cargo, npm, Actions),
  com revisão manual antes de qualquer atualização.

## Reportar um problema

Achou uma falha de segurança? Abra uma issue neste repositório
descrevendo o problema (sem incluir senhas, cookies ou dados de
conta de ninguém). Não publique detalhes exploráveis antes da correção.
