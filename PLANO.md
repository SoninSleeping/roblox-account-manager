# Roblox Account Manager novo — plano inicial

Data: 2026-12-15
Referências do Kaio: prints da interface do Real + repo antigo
ic3w0lf22/Roblox-Account-Manager. Objetivo: um multi account manager
moderno, com visual inspirado no Real (escuro, bege, cards), em Rust
se possível.

## O que foi conferido

- O repo antigo é C#, está arquivado (sem manutenção) e usa licença
  GPL-3.0. Ou seja: serve como referência de funcionalidades, mas
  copiar código dele obriga a abrir o projeto novo na mesma licença.
  Melhor reescrever do zero, limpo.
- Funcionalidades dele que valem reaproveitar como ideia: grupos de
  contas, ordenação, jogos favoritos/recentes, lista de servidores,
  dados locais criptografados.
- O próprio repo alerta: link `rbx-player` gerado pode ser usado por
  outra pessoa para entrar como você e gastar Robux; e multi-cliente
  foi citado por dev da Byfron como possível comportamento malicioso,
  por isso lá vem desligado por padrão.
- O catálogo awesome-muse-skills é enorme (milhares de skills). Não
  precisa instalar nada dele agora: se um dia faltar uma skill
  específica (ex.: Rust/Tauri), a gente escolhe uma, lê o SKILL.md
  inteiro e só então importa — nunca o catálogo todo de uma vez.
- Neste ambiente não há Rust instalado (sem `rustc`/`cargo`) e ele é
  Linux. O protótipo de interface roda no navegador; o build final
  para Windows precisa do PC do Kaio ou de CI (GitHub Actions
  `windows-latest`).

## Stack recomendada

**Tauri 2** — backend em Rust + interface em HTML/CSS/TypeScript.

- É o caminho mais rápido para chegar no visual dos prints (sidebar,
  grid de cards, modal de adicionar conta) sem brigar com toolkit
  gráfico.
- Executável leve no Windows (usa o WebView2, já presente no sistema).
- Rust cuida do que importa: arquivos locais, chamadas à API pública
  do Roblox, abrir o cliente oficial, criptografia.

Alternativas, se ele preferir Rust 100%:

- `egui`/`eframe`: tudo Rust, mas card bonito, avatar redondo e modal
  dão bem mais trabalho e o resultado fica menos parecido com o print.
- `Slint`: meio-termo declarativo, visual bom, ecossistema menor.

## Inventário de funções

Pedido do Kaio em 2026-12-15: todas as funções do projeto original
que forem possíveis. A tabela completa, função por função (original
+ prints do Real), com o que entra, o que entra adaptado e o que
fica fora, está em `FUNCOES.md`. O protótipo v3 já mostra as telas
de Accounts, Groups, Games e Options com essas funções possíveis.

## Escopo seguro da v1

- Organizar contas localmente: username, display name, user ID
  público, avatar (API pública), grupo, favorito, última vez usada,
  anotações.
- Busca, filtro por grupo, ordenação, adicionar/remover/editar card.
- Jogos favoritos/recentes por PlaceId e botão Launch abrindo o
  cliente oficial do Roblox (login normal, pela janela oficial).
- Dados só no PC do usuário, em JSON local. Nenhuma senha guardada.

## Fora do escopo (não vou construir)

- HWID Spoofer, gerador de contas e qualquer parte de executor/injeção.
- Extração de cookie de sessão / auth ticket e login automático com
  token guardado.
- Bypass de multi-instância (abrir vários clientes ao mesmo tempo
  furando a trava do Roblox).

Isso protege as contas do Kaio (token vazado = conta roubada, como o
próprio repo antigo alerta) e mantém o projeto dentro do uso normal.

## Fases

1. **Protótipo de interface** (`prototipo.html`) — visual no estilo
   dos prints, contas fictícias, busca e modal funcionando. ← feito
2. **Esqueleto Tauri** — janela, sidebar e grid reais, CRUD local em
   JSON via comandos Rust.
3. **API pública** — resolver username → user ID/avatar, validar conta
   ao adicionar.
4. **Launch + jogos** — favoritos/recentes por PlaceId, abrir cliente
   oficial, fechar Roblox.
5. **Empacotamento Windows** — instalador, ícone, build via GitHub
   Actions, teste no PC do Kaio.

## Decisões do Kaio (2026-12-15, prints novos)

- **Tauri com Rust mesmo** (ou algo melhor, a meu critério): fechado
  em Tauri 2. Esqueleto em `app/` — frontend reaproveitando o
  protótipo e comandos Rust `load_accounts`, `save_accounts`,
  `roblox_process_stats` e `open_roblox`. Ainda não compilado: aqui
  não há Rust; primeiro build é no PC dele ou em CI Windows.
- Ele quer não logar toda vez, ver no card quando a conta está
  rodando no PC com RAM/CPU (print: 2,2 GB / 8,6%), backup
  export/import criptografado com senha, opções do cliente e
  controlar quanta RAM cada Roblox usa, pensando em 10+ contas a
  ~1 GB cada.

## O que entra, o que não entra — e por quê

Entra:

- **Card com RAM/CPU ao vivo** do cliente oficial rodando no PC
  (leitura de processo via crate `sysinfo`; CPU% exige duas leituras
  com intervalo, senão o número vem errado). Dot verde de "rodando".
- **Options** no estilo dos prints: monitoramento, tray, volume,
  backup export/import criptografado com senha e criptografia local
  com senha mestra (Argon2id + XChaCha20-Poly1305) protegendo os
  dados do manager. Protótipo v2 já mostra essa tela.
- **Sessão sem relogar na conta atual**: quem mantém isso é o
  próprio Roblox no PC depois do login oficial. O manager abre o
  cliente e pronto.

Não entra:

- **Salvar senha do Roblox / cookie / auto cookie refresh / login
  automático trocando de conta.** É exatamente o token que, vazado,
  entrega a conta (alerta do repo antigo). Se ele quiser guardar
  senhas, o caminho seguro é um gerenciador de senhas de verdade
  (ex.: Bitwarden) e colar na janela oficial — não um campo nosso.
- **Multi Roblox / multi-launch com join delay e recover de
  instâncias**, nem **limite forçado de RAM por cliente** para rodar
  10+ contas. Além do risco de ban que o próprio repo antigo cita,
  tecnicamente limitar RAM não faz o cliente "usar 1 GB": um cliente
  que naturalmente usa ~2,2 GB, capado em 1 GB, pagina sem parar ou
  fecha com erro de memória. O que reduz consumo de verdade é
  gráfico/resolução/FPS menores dentro do próprio jogo — e isso é
  configuração do cliente oficial, não do manager.

## Decisões pendentes do Kaio

- Nome do app.
- Ele topa testar o primeiro build no PC dele (instalar Rust +
  Node) ou prefere que eu monte o build via GitHub Actions?

## v0.2.0 (2026-12-15)

Leva de melhorias entregue: avatar/skin pública no card, CSP e
escape de texto, persistência atômica com .bak, backup
criptografado real, tray, abrir/fechar cliente oficial com
confirmação, testes unitários, Dependabot, SECURITY.md e bundle
NSIS preparado (workflow ainda gera só o .exe com --no-bundle;
trocar a linha do workflow gera o instalador). Limites de sempre
mantidos: sem multi-instância, cookie/senha, login automático ou
cap de RAM.

## v0.2.1 (2026-12-15) — auditoria + hardening

Blueprint de segurança do Kaio salvo em
`docs/SEGURANCA-BLUEPRINT.md` como regra permanente. Auditoria
estilo hacker ético em `docs/AUDITORIA-2026-12-15.md`: frontend sem
innerHTML/style inline (CSP sem unsafe-inline), whitelist de URLs
com crate `url`, zeroize no backup (formato v2 com parâmetros
Argon2id gravados, v1 compatível), cache/cooldown de avatar,
processo oficial por nome exato, erros genéricos, limites anti-DoS,
lockfiles versionados. Skills novas do catálogo consultadas:
security-pro-dev e sast-dast-pro.

## Nota 2026-12-16 — Freefall fora do escopo

Agente de voz/tela pra macOS (alternativa ao Skydive) avaliado a
pedido do Kaio e não integrado: outro produto, novo, sem
assinatura, com acesso a tela/microfone — contra o blueprint de
privacidade deste organizador local. Detalhe em
`docs/CONFORMIDADE.md`.


## v0.4.0 (2026-12-16)

Games reais (busca omni-search/PlaceId, favoritos/recentes,
servidores públicos, Join VIP validado), settings persistentes em
`app-state.json` com alertas de RAM/fechamento, edição de conta,
grupos de verdade, importação em lote de usernames, atalhos e nova
passada de auditoria. Pendências conhecidas: instalador NSIS depende
da linha do workflow, assinatura de código é paga, nome final do app
segue sem decisão.

## v0.5.0 (2026-12-16)

Regra central aprovada pelo Kaio: cada conta tem perfil persistente
próprio no navegador (Edge/Chrome, escolha lembrada nas settings),
várias contas logadas em perfis separados, e o Jogar abre o Player
só da conta escolhida a partir do perfil dela — modal de escolha do
jogo (favoritos/recentes/último jogo por conta) abrindo a página
oficial do jogo no perfil; o Play de lá inicia o Player naquela
conta. Botão Autenticar abre o perfil no login oficial; indicador
honesto de perfil pronto (marcação manual + existência da pasta do
perfil, sem ler sessão); última conta utilizada persistida e
destacada. Limitação registrada: `roblox://` não identifica conta
(usa a sessão atual do Player), então servidor/VIP pela aba Games
continua assim, com alternativa "abrir no perfil de uma conta".
App nunca lê/copia/guarda senha, cookie ou sessão; um Player por
vez, sem multi-instância nem login automático.

## v0.5.1 (2026-12-16)

Integração da revisão da v0.5.0-dev paralela do Kaio: perfil por
conta via `--user-data-dir` em `account-browser-profiles/` na
pasta de dados do app, wipe removendo perfis/sessões, docs de
privacidade/segurança/blueprint precisos. Workflow do zip era
idêntico ao nosso (sem NSIS); dependências e CSP iguais.

## v0.6.0 (2026-12-16)

Leva de melhorias: backup completo (contas + estado + histórico
local, formato v3 com compatibilidade v1/v2; perfis/sessões nunca
entram), saúde pública da conta pelo user_id (username/display
name mudados, banida/desativada, criação, amigos/seguidores),
botões por conta pras páginas oficiais de status
(`/report-appeals`), configurações e segurança dentro do perfil
dela (app não lê nem guarda moderação — sem sessão/cookie, sem API
autenticada), mais jogado/recentes por conta em duas fontes
rotuladas (histórico local deste app + favoritos públicos via API,
indisponível sem contorno quando a privacidade bloqueia), Games
com jogadores em lote, filtros/ordenação de servidores e copiar
link, tamanho e limpeza do perfil por conta, visão compacta,
arrastar pra reordenar, atalhos (`?`) e Ctrl+K com jogos
favoritos. Caçada de falhas: save de estado não reverte edição
mais nova, ordenação recente por timestamp, cache de resolve com
teto, colisão de username renomeado não apaga outra conta, grupo
vazio rejeitado no Rust. Limites mantidos: sem senha/cookie/sessão,
sem multi-instância, sem login automático, sem cap de RAM, sem
presença/rastreamento.

## v0.6.2 (2026-12-17)

Interface no estilo dos prints que o Kaio mandou: cards grandes centrados, ícones info/editar/excluir com tooltip, modal de informações com grade de campos e ações em lista, modal editar com alias persistido (validado no Rust) e adicionada em. Correções: cascata dos cards, cores de avatar, versão exibida e busca de jogo sem re-render a cada tecla. Código do Kaio (multi_instance) intacto.

## v0.6.1 (2026-12-16)

Leva sobre a base com os commits próprios do Kaio (módulo dele
intacto, byte a byte; build segue vermelho pelos erros
pré-existentes dentro dele — ver relatório da leva). Melhorias
nossas, modulares: aba Games com seção "Em alta agora" (lista
pública oficial Top Trending via explore-api, host fixo,
cooldown/429, parse testado em logic.rs), painel de detalhes da
conta (saúde pública, mais jogado/recentes/favoritos públicos,
perfil e ações num modal só), filtros rápidos por chips (grupo,
papel, perfil pronto/pendente) combinando com a busca, janela
lembrada entre aberturas (tamanho/posição/maximizada validados
nas settings, gravados pelo handler da janela sem o save do
frontend reverter) e `docs/EXTENSOES.md` preparando o fluxo do
Kaio adicionar coisas novas sem quebrar o resto. Limites
mantidos: sem senha/cookie/sessão, sem login automático, sem
cap de RAM, sem presença/rastreamento.

- 2026-12-16: disparo de build de validação no GitHub Actions (commit só de documentação, sem mudança de código).
