# Auditoria de segurança (hacker ético) — v0.2.1

Data: 2026-12-15. Escopo: código inteiro do app (frontend, Rust,
configuração, dependências), seguindo `SEGURANCA-BLUEPRINT.md`.
Método: leitura como atacante (SAST manual + revisão de fronteiras),
testes negativos novos e compilação/clippy locais pro alvo Windows.

Modelo de ameaça (1 parágrafo): o ativo é a lista de contas do
usuário e a senha do backup; os atacantes plausíveis são (a) um
backup/arquivo adulterado importado, (b) uma conta com nome/display
name malicioso vindo da API, (c) outro processo local tentando se
passar pelo cliente do Roblox, e (d) a rede/API pública devolvendo
dado inesperado. O frontend é tratado como não confiável: tudo que
importa é validado de novo no Rust.

## Achados e correções

### Médios
1. **Frontend renderizava com `innerHTML`** (`main.js`, mesmo com
   escape) e `<style>`/atributos `style=` inline forçavam
   `style-src 'unsafe-inline'` na CSP. Um escape esquecido no futuro
   viraria XSS dentro do webview com acesso ao IPC.
   Correção: renderização 100% `createElement`/`textContent`/
   `setAttribute`, CSS em `style.css` externo, CSP sem
   `unsafe-inline` e sem `img-src data:`.
2. **Senha do backup ficava no DOM** depois de fechar o modal e
   vivia em `String` comum no Rust, sem zeroize; chave derivada e
   plaintext idem. Correção: campos limpos ao usar/fechar;
   `Zeroizing` em senha, chave e plaintext no Rust. Limite honesto:
   a senha atravessa o IPC como string comum (limite do Tauri) e a
   cópia interna da chave dentro da struct da cifra não é zeroizada
   pela crate.
3. **`close_roblox` matava qualquer processo com nome contendo
   "robloxplayer"** — um executável malicioso com esse nome no meio
   seria fechado (e o monitoramento o trataria como cliente).
   Correção: nome exato do executável oficial
   (`RobloxPlayerBeta.exe` e variantes).
4. **Sem cooldown/cache de avatar**: botão "todas" martelava a API
   pública em sequência sem pausa (risco de HTTP 429 e de parecer
   abuso). Correção: cache de 10 min + cooldown global no Rust,
   pausa de 450 ms entre contas e guarda anti-clique-duplo no
   frontend; 429 vira mensagem clara.

### Baixos
5. **`valid_avatar_url` parseava host na mão** (split por `/`):
   userinfo/porta/backslash eram casos de borda frágeis.
   Correção: parser oficial `url`, exige https, host
   `*.rbxcdn.com`, sem userinfo, porta só 443.
6. **`open_roblox` sem whitelist formal** e PlaceId sem teto de
   tamanho. Correção: PlaceId `u64` validado e
   `validate_open_url` com crate `url` (só `roblox://` e
   `https://*.roblox.com`, sem credenciais embutidas). A URL final
   não contém metacaracteres de shell, então o `cmd /C start` não
   tem superfície de injeção.
7. **Erros vazavam detalhe** (username na mensagem, erro de IO cru,
   `console.warn` com objeto de erro). Correção: mensagens genéricas
   pro usuário, sem contas/IDs/caminhos em log ou toast de erro.
8. **Resposta da API era parcialmente confiável**: display name sem
   limite/controle e username resolvido sem revalidar podiam quebrar
   a persistência. Correção: valida/trunca/filtra no Rust.
9. **DoS local**: `accounts.json` sem teto de leitura, senha de
   backup sem teto, parâmetros Argon2 fixos e não gravados (trocar
   os parâmetros quebraria backups antigos). Correção: teto de
   5 MiB na leitura, senha ≤ 1024, formato de backup v2 gravando
   m/t/p (64 MiB/3/1, acima do mínimo OWASP) com tetos anti-DoS na
   importação e compatibilidade com backups v1.
10. **Escrita atômica sem fsync nem revalidação** do JSON gerado.
    Correção: `.tmp` → revalida → fsync → `.bak` → rename.
11. **Dependências**: `rand` inteira só pra salt/nonce (trocada por
    `getrandom` direto); `ureq` com features explícitas
    (`json`+`tls`/rustls, sem gzip). Novas crates justificadas:
    `url` (whitelist do blueprint) e `zeroize` (higiene de memória).
    Lockfiles (`Cargo.lock`, `package-lock.json`) passam a ser
    versionados. `npm audit` não rodou neste ambiente (endpoint do
    registry bloqueado); Dependabot cobre cargo/npm/Actions.

### Já estava certo (verificado)
- Capabilities mínimas (`core:default`, sem fs/shell genérico);
  devtools não habilitado fora de debug.
- Nenhuma senha/cookie/token do Roblox salvo; login só na janela
  oficial; monitoramento de processo é só leitura.
- Backup Argon2id + XChaCha20-Poly1305 com salt/nonce de CSPRNG;
  teto de 500 contas e de 5 MiB no backup; validação de username,
  tamanhos e dedupe no Rust; escrita atômica com `.bak` e fallback.
- APIs públicas com hosts fixos, timeout de 10 s e User-Agent
  próprio; `user_id` numérico antes de montar URL. Mantido `ureq`
  (rustls) em vez de `reqwest`: com URLs https hardcoded, equivale
  ao `https_only` e o binário fica menor (orçamento do blueprint).
- Rede/cripto/processos fora da thread da interface
  (`spawn_blocking`).

## Checklist do blueprint
- Clippy/testes: a lógica pura foi separada em
  `app/src-tauri/src/logic.rs` (sem Tauri) e rodou de verdade neste
  ambiente: `cargo clippy --all-targets -- -D warnings` limpo e
  10 testes unitários passando (whitelist de URL, truques de
  avatar_url — um teste pegou o caso backslash e a validação foi
  endurecida —, nome exato de processo, limites anti-DoS,
  compatibilidade de backup v1, roundtrip com senha errada). O
  crate inteiro com Tauri não compila neste Linux (sem webkit2gtk
  nem SDK do Windows/MSVC pro `ring`); a compilação completa é a do
  GitHub Actions no Windows, monitorada pelas issues de build.
- Nenhuma permissão nova em `capabilities/`.
- Dependências novas indispensáveis e justificadas acima.
- Frontend sem inserção de HTML dinâmico e sem script/style inline
  (conferido também no `dist/` gerado).

## Skills consultadas
Do catálogo do Kaio (lidas inteiras, nada instalado, nenhum script
de terceiros executado), além das já usadas na v0.2.0:
- **security-pro-dev**: modelo de ameaça escrito acima, testes
  negativos, erros genéricos, rate limiting e lockfiles versionados
  vieram dela.
- **sast-dast-pro**: método da auditoria (SAST manual com regras
  próprias pro stack: sinks de HTML, comandos de shell, segredos;
  triagem por severidade e loop de correção). DAST não se aplica a
  app desktop local sem servidor; a parte dinâmica foi o teste de
  build/artefatos.
