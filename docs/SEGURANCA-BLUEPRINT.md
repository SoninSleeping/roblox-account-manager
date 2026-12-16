# Blueprint de segurança, arquitetura e performance (Tauri 2 + Rust)

Regras permanentes do projeto, definidas pelo Kaio em 2026-12-15.
Objetivo: organizador de contas Roblox ultraleve, offline-first,
privado e blindado. Nenhum código novo pode violar isto.

## 1. Fronteira de confiança

Frontend (`app/src/`) é zona não confiável:
- Só HTML semântico, CSS moderno e Vanilla JS. Sem frameworks.
- Nunca acessa arquivos, processos ou rede direto; tudo via IPC.
- XSS zero: nunca `innerHTML`/`outerHTML`/`insertAdjacentHTML`/`eval`
  com dados dinâmicos. Só `textContent`, `createElement`,
  `setAttribute`. Sem script/style inline; CSP estrita.

Backend Rust (`app/src-tauri/src/`) é zona segura:
- Zero trust nos inputs do frontend: validar tamanho, caracteres,
  tipos e limites antes de processar.
- Capabilities com privilégio mínimo; proibido `fs:allow-*-all` e
  `shell:allow-execute` genérico.
- Whitelist de URLs com parser oficial (`url` crate): só `roblox://`
  e `https://*.roblox.com`. Bloquear `file://`, `javascript:` etc.
- Processos do Roblox: só ler CPU/RAM. Nunca injetar nem manipular
  memória de outro processo.

## 2. Criptografia, memória e disco

- Nunca ler, extrair, copiar ou enviar senha, cookie `.ROBLOSECURITY` ou token de sessão. É permitido iniciar o Edge/Chrome em perfis isolados persistentes (`--user-data-dir` por conta na pasta de dados do app), deixando o próprio navegador manter sua sessão normalmente; o app não inspeciona esse armazenamento.
- `accounts.json` com escrita atômica: `.tmp` -> valida JSON -> `.bak`
  -> renomeia. Criptografia local transparente no Windows, se um dia
  entrar, é via DPAPI do usuário logado.
- Backup: Argon2id (parâmetros fortes) + XChaCha20-Poly1305, salt e
  nonce aleatórios via CSPRNG (`OsRng`).
- Higiene de memória: senhas de backup, chaves derivadas e buffers
  descriptografados com `zeroize`/`ZeroizeOnDrop`.
- Logs seguros: nunca imprimir contas, IDs, caminhos pessoais ou dump
  de dados sensíveis.

## 3. APIs públicas do Roblox

- TLS estrito: HTTPS only, timeout máximo de 10 s, User-Agent limpo.
- Anti-SSRF/path traversal: nunca concatenar input cru na URL;
  `user_id` estritamente numérico (`u64`) antes de montar a chamada.
- Cache e cooldown nas atualizações de avatar (evitar HTTP 429).

## 4. Leveza e performance

- Orçamento de dependências: `std` primeiro; crate nova só se
  indispensável.
- Nada bloqueia a thread da interface: rede, Argon2id e leitura de
  processos em `spawn_blocking`/async.
- Produção limpa: devtools e logs de debug fora de `debug_assertions`.

## 5. Checklist antes de concluir qualquer tarefa

1. Compila sem avisos (`cargo clippy -- -D warnings`)?
2. Testes unitários passam (`cargo test`)?
3. Nenhuma permissão nova desnecessária em `capabilities/`?
4. Dependência nova era indispensável?
5. Frontend sem `innerHTML` e sem scripts inline?
