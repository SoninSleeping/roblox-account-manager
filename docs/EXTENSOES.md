# Como adicionar coisas novas sem quebrar o resto

Guia rápido pro Kaio plugar feature nova no app e continuar
recebendo as levas de melhoria sem conflito. A regra de ouro:
**feature nova entra em arquivo/módulo próprio ou em ponto de
extensão marcado**, e o resto do app não precisa saber dela.

## Mapa do projeto

| Peça | Onde | Pra quê |
|---|---|---|
| Frontend | `app/src/index.html`, `main.js`, `style.css` | Telas. Zona não confiável: só `createElement`/`textContent`, sem `innerHTML`, sem script/style inline. |
| Lógica pura | `app/src-tauri/src/logic.rs` | Validação, whitelist, backup, parse de API. Sem Tauri: dá pra testar em qualquer máquina. |
| Comandos/IPC | `app/src-tauri/src/lib.rs` | Ponte frontend ↔ Rust, rede, arquivos, processos, janela, tray. |
| Módulo próprio | `app/src-tauri/src/<nome>.rs` | Feature isolada tua: arquivo teu, comandos teus. |
| Estado | `accounts.json` + `app-state.json` na pasta de dados | Contas e preferências/grupos/jogos. Escrita atômica com `.bak`. |
| Docs | `README.md`, `PLANO.md`, `docs/` | Cada leva registra o que entrou. |

## Adicionar um comando Rust novo

1. Cria teu módulo em `app/src-tauri/src/<nome>.rs` com os
   comandos marcados `#[tauri::command]`.
2. Em `lib.rs`, registra **só duas coisas**: `mod <nome>;` no topo
   e os comandos na lista do `generate_handler!`. Não mexe nos
   comandos existentes — assim as próximas levas não conflitam
   com o teu código.
3. Input do frontend é **zero trust**: valida tipo, tamanho e
   faixa antes de usar (olha os validadores em `logic.rs` como
   modelo). URL só pela whitelist (`validate_open_url`); rede só
   pra host fixo escrito no código, https, timeout de 10 s,
   cooldown e 429 tratado (modelo: `get_json`/`game_cooldown`).
4. Dependência nova: só se indispensável, e anota no `PLANO.md`
   por quê. Crate só-Windows vai em
   `[target.'cfg(windows)'.dependencies]` pra não pesar nos
   outros alvos nem quebrar teste local.

## Adicionar uma tela ou botão

1. HTML em `index.html` (semântico, sem inline), estilo em
   `style.css`, comportamento em `main.js`.
2. Renderização só com `createElement`/`textContent`/
   `setAttribute` — nunca `innerHTML` com dado dinâmico
   (blueprint, XSS zero).
3. Botão de card/linha: usa `actionButton(classe, rótulo, ação,
   nome, título)` e trata a ação no handler central de clique
   (`document.addEventListener("click", ...)` em `main.js`).
   Ação nova = um `else if` novo, sem tocar nas existentes.
4. Modal novo: `<dialog id="...">` no HTML + `openModal("...")`.
   Fechar já funciona com Esc e `[data-close]`.

## Adicionar uma preferência (setting)

1. Campo novo em `Settings` (`logic.rs`) com
   `#[serde(default)]` — estado antigo continua abrindo.
2. Validação em `validate_settings`: faixa/formato sãos; valor
   absurdo é rejeitado ou descartado, nunca quebra o boot.
3. Round-trip no frontend: `stateToBackend()`/`stateFromBackend()`
   em `main.js`. Setting que só o Rust grava (ex.: geometria da
   janela) precisa do merge em `save_state` pra o save do
   frontend não reverter — copia esse padrão.

## Adicionar dado novo na conta ou no jogo

1. Campo em `Account`/`GameEntry` (`logic.rs`) sempre com
   `#[serde(default)]` (arquivo antigo e backup antigo abrem).
2. Validação em `validate_accounts`/`validate_games` com teto
   de tamanho/quantidade (anti-DoS).
3. Round-trip em `toBackend()`/`fromBackend()` (conta) ou
   `stateToBackend()`/`stateFromBackend()` (jogo).

## Checklist antes de commitar (blueprint)

- [ ] Frontend sem `innerHTML`/`eval`/inline; CSP intacta.
- [ ] Input validado no Rust; URL só whitelist; host de rede fixo.
- [ ] Nada de senha/cookie/sessão lida, copiada ou guardada.
- [ ] `node --check app/src/main.js` e build do frontend ok.
- [ ] Lógica pura nova com teste em `logic.rs` (`mod tests`).
- [ ] Versão sincronizada se for release (package.json/lock,
      Cargo.toml/lock, tauri.conf.json, HTML, User-Agent).
- [ ] Registra a mudança no `PLANO.md` (e no `README.md` se for
      visível pro usuário).

## Como as levas de melhoria tratam teu código

- Arquivo/módulo teu não é editado, removido nem "corrigido"
  pelas levas — mesmo se o build estiver vermelho por causa
  dele. O relatório separa o que é da leva (testado local) do
  que já estava quebrado.
- Se tu subir algo novo no meio de uma leva, a leva para e
  relata em vez de sobrescrever teu commit.
- Conflito de verdade (mesma linha dos dois lados) é resolvido
  mantendo o teu comportamento e adaptando a leva ao redor.
