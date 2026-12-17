# Organizador de contas de Roblox

App desktop em Tauri 2 (Rust + interface web) para organizar contas
de Roblox: grupos, papel/aparelho de cada conta (ex.: jogando neste
PC, AFK no celular), favoritos, último uso, jogos favoritos/recentes,
servidores públicos, temas, backup criptografado e monitoramento de
RAM/CPU do cliente oficial rodando no PC.

Escopo: organização e monitoramento. Não guarda senha nem cookie de
sessão, não faz login automático e não abre várias instâncias ao
mesmo tempo — login é sempre na janela oficial do Roblox.

## Arquivos

- `prototipo.html` — interface clicável no navegador (contas salvas
  no navegador via localStorage, só para testar o visual/fluxo).
- `app/` — o app Tauri de verdade. Frontend em `app/src/`, backend
  Rust em `app/src-tauri/src/lib.rs` (comandos `load_accounts`,
  `save_accounts`, `roblox_process_stats`, `open_roblox`).
- `PLANO.md` — plano e decisões. `FUNCOES.md` — inventário função
  por função do projeto original e dos prints de referência.

## Rodar no PC (Windows)

Pré-requisitos: Node.js LTS e Rust (rustup) com as ferramentas de
build do Visual Studio que o instalador do Rust indicar.

```powershell
cd app
npm install
npm run tauri dev
```

## Build pelo GitHub Actions

Suba esta pasta para um repositório e rode manualmente o workflow
**Build Windows** na aba Actions; o `.exe` sai como artifact. O
workflow está em `.github/workflows/build-windows.yml` e compila
sem instalador por enquanto (`--no-bundle`).

## Como adicionar e jogar (regra central: um perfil por conta)

Cada conta tem um **perfil persistente próprio** no Edge ou Chrome
(escolhido nas Options; automático = Edge, depois Chrome), num
diretório isolado dentro da pasta de dados do app
(`account-browser-profiles/`), sem misturar com teus perfis
pessoais do navegador. Apagar todos os dados locais remove esses
perfis e as sessões guardadas neles. A sessão
de cada conta fica guardada pelo próprio navegador, então dá pra
manter várias contas logadas ao mesmo tempo, cada uma no seu perfil
— fechou o gerenciador, abriu amanhã, continua logado enquanto o
Roblox não pedir autenticação de novo. O app nunca lê, copia ou
guarda senha, cookie ou sessão.

1. **Salvar conta** — adiciona só o username (avatar/skin vêm da API
   pública). A senha nunca entra no app.
2. **Autenticar** — no card, "🔑 Autenticar" abre o perfil daquela
   conta na página oficial de login. Loga uma vez lá dentro e marca
   "já loguei neste perfil" no card (indicador 🟢 perfil pronto; 🟡 =
   perfil criado mas login não confirmado; ⚪ = primeiro login
   pendente). O app só confere se a pasta do perfil existe — não lê
   a sessão nem promete que ela continua válida.
3. **Jogar nesta conta** — aperta "▶ Jogar nesta conta", escolhe o
   jogo (favoritos, recentes e o último jogo daquela conta) e a
   página oficial do jogo abre **no perfil dela**. Apertando Play
   lá, o Roblox Player abre naquela conta — um Player por vez.

Limitação importante: o protocolo `roblox://` não recebe
identificação segura da conta do navegador; ele entra com quem já
está logado no Player. Por isso o "▶ Entrar" da aba Games (servidor
específico/VIP) usa a sessão atual do Player, e pra conta específica
o caminho confiável é "👤 No perfil…" (ou o Jogar do card), que
inicia a partir do perfil autenticado.

## v0.6.2 (cards estilo prints, info/editar por ícone)

Grid de cards grandes com avatar circular, nome (alias se tiver), ID, RAM/CPU quando rodando, três botões de ícone com tooltip — ⓘ Informações da conta (grade de campos + ações), ✎ Editar (alias, descrição, grupo, papel; trocar senha abre a página oficial no perfil dela) e 🗑 Excluir do organizador — e botão grande ▶ Jogar. Sem campo de Robux/cookie: saldo e sessão nunca são lidos pelo app.

## v0.6.1 (em alta, detalhe da conta, filtros, janela lembrada)

- Games ganha "🔥 Em alta agora": jogos populares da lista
  pública oficial (Top Trending), com favoritar, servidores e
  abrir no perfil de uma conta.
- Card ganha "ⓘ Detalhes": painel único com saúde pública, mais
  jogado/recentes/favoritos públicos, estado/tamanho do perfil
  e todas as ações da conta.
- Filtros rápidos por chips (grupo, papel, perfil
  pronto/pendente) combinando com a busca.
- A janela lembra tamanho, posição e maximizada entre aberturas.
- `docs/EXTENSOES.md`: como adicionar comando, tela, setting ou
  dado novo sem quebrar o resto (pontos de extensão do projeto).

## v0.6.0 (backup completo, saúde da conta, histórico local)

- **Backup completo**: contas + grupos, jogos favoritos/recentes,
  preferências, navegador, última conta e histórico local, no
  mesmo arquivo criptografado (formato v3; backup antigo só de
  contas continua importando). Nunca inclui perfis de navegador
  nem sessões — depois de restaurar, loga de novo em cada perfil.
- **Saúde pública da conta**: atualizar pelo user_id detecta
  username/display name mudados e conta banida/desativada
  (API pública, sem login), com data de criação e contagem pública
  de amigos/seguidores no card.
- **Status/Configurações/Segurança por conta**: botões abrem as
  páginas oficiais (`/report-appeals`, `/my/account`, aba de
  segurança) dentro do perfil daquela conta. Avisos, punições e
  ban aparecem lá, logado na página oficial — o app não lê nem
  guarda nada disso, sem sessão/cookie e sem API autenticada.
- **Mais jogado e recentes por conta**, em duas fontes rotuladas:
  histórico local deste app (contagem + último acesso do que foi
  aberto pelo perfil dela aqui) e favoritos públicos da conta via
  API pública (se a privacidade bloquear, mostra indisponível sem
  tentar contornar). Sem presença nem rastreamento.
- **Games**: atualizar jogadores online dos favoritos/recentes em
  lote, filtros de servidor (ping máximo, faixa de jogadores),
  ordenação por ping e copiar link oficial do jogo/servidor.
- **Perfis**: tamanho em disco do perfil de cada conta e limpar o
  perfil só daquela conta (com confirmação e proteções
  anti-symlink), sem tocar nas outras.
- **UX**: visão compacta persistida, arrastar pra reordenar contas
  dentro do grupo, modal de atalhos (`?`) e Ctrl+K encontrando
  também jogos favoritos.

## v0.5.1 (aproveitado da versão paralela do Kaio)

Revisão da v0.5.0-dev que o Kaio fez em paralelo: o perfil por
conta agora abre com `--user-data-dir` próprio dentro da pasta de
dados do app (isolamento total, sem poluir os perfis pessoais do
navegador; no automático a pasta leva o nome do navegador real),
o "apagar todos os dados locais" remove também os perfis e as
sessões guardadas neles, e privacidade/segurança/blueprint
descrevem isso com precisão. Mantidos da nossa v0.5.0: marcação
manual "já loguei", último jogo por conta, seletor "No perfil…"
na aba Games e fallback de navegador. Atenção: perfis criados
pela v0.4.1/v0.5.0 no navegador pessoal não migram — loga de novo
uma vez no perfil novo de cada conta.

## v0.5.0 (perfil persistente por conta + Jogar na conta certa)

Corrige a falha do fluxo anterior: o Jogar não usava
necessariamente a conta selecionada. Agora cada conta tem perfil
persistente próprio no navegador e o Jogar é específico por conta:
modal de escolha do jogo (favoritos/recentes/último jogo da conta,
lembrado por conta) abrindo a página oficial do jogo no perfil
dela (`open_account_browser` com destino validado no Rust:
home/login/jogo, URL remontada de PlaceId u64). Botão Autenticar
abre o perfil no login oficial; indicador honesto de perfil
(marcação manual "já loguei" + existência da pasta do perfil via
`account_profile_status`, sem ler conteúdo); navegador
Edge/Chrome/Automático lembrado nas settings com fallback oferecido
se o escolhido não existir; última conta utilizada persistida e
destacada. Na aba Games, aviso explícito de que o Entrar via
`roblox://` usa a sessão atual do Player e botão "👤 No perfil…"
com seletor de conta. Sem senha/cookie/sessão no app, sem
multi-instância, sem login automático.

## v0.4.1 (fluxo de adicionar conta)

Modal deixa claro que só o username é salvo e a senha nunca entra no
app; depois de salvar, opção imediata de abrir o login oficial ou
copiar o username. Card ganhou "Copiar username", "Login oficial" e
"Jogar" (página inicial oficial), com destaque pra conta ativa deste
PC e oferta de marcar a conta como ativa ao abrir o login dela.
Páginas oficiais são constantes validadas no Rust
(`open_official_page`: só "login"/"home"); sem senha guardada, sem
digitação automática, sem login automático. Botão "Abrir conta no
navegador" lança Edge/Chrome (caminhos fixos, sem shell) com perfil
separado por conta (`--profile-directory` sanitizado): loga uma vez
na página oficial dentro do perfil e depois abre direto na conta,
com a sessão guardada pelo próprio navegador.

## v0.4.0 (games de verdade + settings que persistem)

Recomendação aplicada: a tela Games saiu do exemplo — busca por nome
(omni-search pública) ou PlaceId, ícone/jogadores reais, favoritos e
recentes persistidos, servidores públicos ordenados do mais vazio pro
mais cheio com entrar direto no servidor, e Join VIP por link oficial
validado e remontado no Rust. Options deixou de ser decorativa: tema,
intervalo de monitoramento, limite de alerta de RAM, fechar pra
bandeja e mostrar RAM/CPU persistem em `app-state.json` (escrita
atômica, validação no Rust), com alerta quando a RAM passa do limite
e quando o cliente fecha. Contas ganharam edição (grupo/papel/notas),
grupos criáveis/renomeáveis/excluíveis, importação de vários usernames,
busca por display name/grupo/notas, Ctrl+K e aria-labels. Caçada de
falhas: abertura de URL no Windows trocou `cmd /C start` por rundll32
(sem shell, `&` de servidor/VIP não vira separador de comando),
poll só re-renderiza quando algo muda, contraste do texto secundário
subiu e os itens decorativos (volume, utilidades "em breve") saíram.

## v0.3.0 (conformidade + UX)

A partir dos prints que o Kaio trouxe: `docs/CONFORMIDADE.md`
mapeia os 40 requisitos (LGPD/CDC/Marco Civil/segurança) item a
item com status honesto; `PRIVACIDADE.md` e `TERMOS.md` curtos;
Options ganhou "Sobre e privacidade" com portabilidade (backup
criptografado) e botão "Apagar todos os dados locais" (exclusão
LGPD, comando Rust com whitelist de arquivos). Licenças de
terceiros em `docs/THIRD-PARTY-LICENSES.md`. UX/animação só com
CSS/JS vanilla: stagger nos cards, hover com elevação, press
feedback, modal a partir do clique, toast elástico, transição de
abas, skeleton no avatar, foco visível, alvos maiores e respeito
a `prefers-reduced-motion`. Freefall avaliado e fora do escopo
(ver `docs/CONFORMIDADE.md`).

## v0.2.1 (auditoria de segurança)

Hardening seguindo `docs/SEGURANCA-BLUEPRINT.md`; relatório completo
em `docs/AUDITORIA-2026-12-15.md`. Resumo: frontend sem
`innerHTML`/style inline e CSP sem `unsafe-inline`, whitelist de
URLs com parser oficial, `zeroize` em senha/chave/plaintext do
backup (formato v2 com parâmetros Argon2id gravados, backups v1
continuam abrindo), cache/cooldown de avatar com tratamento de
HTTP 429, fechar/monitorar só o executável oficial exato, erros
genéricos sem dados sensíveis, limites anti-DoS e lockfiles
versionados.

## v0.2.0

- Avatar/skin real no card (APIs públicas oficiais do Roblox),
  display name e ID resolvidos ao adicionar; botão ⟳ por conta e
  "Atualizar avatares" pra todas.
- Segurança: CSP restritiva, sem script inline, texto escapado,
  validação completa no Rust, escrita atômica com `.bak` e
  fallback se o JSON corromper.
- Backup export/import criptografado de verdade (Argon2id +
  XChaCha20-Poly1305, senha mínima de 8, nunca salva).
- Bandeja do sistema (fechar minimiza; menu Abrir/Sair), botão
  Abrir Roblox atualizando o último uso, fechar cliente oficial
  com confirmação, erros em toast visível.
- Testes unitários Rust (validações, roundtrip do backup,
  compatibilidade com o `accounts.json` antigo), Dependabot e
  `SECURITY.md`.
- Bundle NSIS preparado (instalador por usuário, publisher e
  descrições). Pra gerar o instalador no Actions, trocar no
  workflow a linha do build de
  `npm run tauri build -- --no-bundle` para `npm run tauri build`
  e o `path` do artifact para
  `app/src-tauri/target/release/bundle/nsis/*.exe`.
  Assinatura de código (o que mais reduz alerta do SmartScreen/
  Defender) exige certificado pago; sem ele, o aviso na primeira
  abertura continua possível.
