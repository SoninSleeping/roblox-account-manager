# Conformidade — os 40 requisitos, item a item

Avaliação honesta em 2026-12-16, a partir da lista "40 requisitos
para seu app feito com IA não ser processado" (LGPD, CDC, Marco
Civil e segurança) que o Kaio trouxe.

Contexto que muda tudo: este é um app **pessoal, local e offline**,
sem servidor, sem conta própria, sem venda, sem assinatura, sem
publicidade e sem coleta de dados de terceiros. Boa parte da lista
foi feita pra SaaS que cobra e guarda dados de clientes — aqui,
vários itens são "não se aplica" de verdade, e está dito por quê.
Se um dia o app for distribuído ou cobrado, os itens marcados
**pendente se distribuir** precisam ser resolvidos antes.

Legenda: ✅ feito · ➖ não se aplica (com motivo) · 🟡 parcial ·
⏳ pendente se distribuir/cobrar.

| # | Requisito | Status | Como está |
|---|---|---|---|
| 1 | Autenticação segura | ➖/✅ | O app não tem login próprio; o login do Roblox é sempre na janela oficial. A única senha é a do backup, derivada com Argon2id e nunca salva. |
| 2 | Controle de acesso | ✅ | Um usuário, no próprio PC; capabilities do Tauri no mínimo (`core:default`), sem acesso amplo a arquivos/shell. |
| 3 | Criptografia de dados | ✅ | Backup Argon2id + XChaCha20-Poly1305; `accounts.json` só tem dados públicos (username, grupo, papel) com escrita atômica e `.bak`. |
| 4 | HTTPS/TLS | ✅ | Só APIs públicas oficiais via HTTPS (rustls), hosts fixos no código, timeout de 10 s. |
| 5 | Hashing de senhas | ✅ | Sem senha de usuário; senha do backup vira chave via Argon2id (64 MiB/3 iterações), nunca gravada. |
| 6 | SQL Injection | ➖ | Não há banco SQL nem servidor. |
| 7 | XSS/CSRF | ✅/➖ | Sem `innerHTML`/inline, CSP estrita sem `unsafe-inline`, zero trust no Rust. CSRF não se aplica: sem sessão web. |
| 8 | Rate limiting | ✅ | Cache de avatar (10 min), cooldown entre chamadas, pausa entre contas, HTTP 429 tratado. |
| 9 | Proteção de APIs | ✅ | Whitelist de hosts, username/ID validados, sem concatenar input cru em URL, User-Agent próprio. |
| 10 | Auditoria de dependências | ✅ | Dependabot (cargo/npm/actions), lockfiles versionados, licenças em `THIRD-PARTY-LICENSES.md`. |
| 11 | Política de privacidade | ✅ | `PRIVACIDADE.md` + resumo em Options → Sobre e privacidade. |
| 12 | Bases legais (LGPD) | ✅ | Sem coleta por servidor: o tratamento é local, a pedido do próprio usuário, sobre dados públicos das contas dele. |
| 13 | Minimização de dados | ✅ | Só o necessário pra organizar: username, display name, ID público, avatar público, grupo, papel, favorito, último uso. |
| 14 | Finalidades documentadas | ✅ | `PRIVACIDADE.md` e este documento. |
| 15 | Gestão de consentimento | ➖ | Nada é coletado; adicionar conta, exportar e apagar são ações explícitas do usuário. |
| 16 | Política de cookies | ➖ | O app não usa cookies nem rastreadores. Documentado na privacidade. |
| 17 | Direitos dos titulares | ✅ | Acesso, correção, portabilidade (backup exportável) e exclusão (botão apagar dados) direto no app, sem intermediário. |
| 18 | Exclusão de dados | ✅ | Options → Apagar todos os dados locais remove `accounts.json`, `.bak` e `.tmp` com confirmação dupla. |
| 19 | Retenção de dados | ✅ | Dados ficam até o usuário apagar; sem prazo escondido nem cópia em servidor. |
| 20 | Contratos com operadores | ➖ | Sem servidor e sem operadores tratando dados; a única consulta externa é API pública do Roblox. |
| 21 | Termos de uso | ✅ | `TERMOS.md`, incluindo não afiliação com a Roblox Corporation e respeito aos Termos do Roblox. |
| 22 | Transparência de preços | ➖ | Grátis, sem venda. |
| 23 | Cobranças transparentes | ➖ | Não há cobrança. |
| 24 | Cancelamento de assinaturas | ➖ | Não há assinatura. |
| 25 | Política de reembolso | ➖ | Não há pagamento. |
| 26 | Identificação do fornecedor | ⏳ | App pessoal sem CNPJ/endereço inventados. Se distribuir, identificar o responsável de verdade antes. |
| 27 | Publicidade transparente | ➖ | Sem anúncios. |
| 28 | Depoimentos autênticos | ➖ | Sem marketing nem depoimentos. |
| 29 | Licenças de uso | 🟡 | Licenças de terceiros mapeadas em `THIRD-PARTY-LICENSES.md`. A licença do próprio projeto é decisão do Kaio, ainda não tomada. |
| 30 | Transparência sobre IA | ✅ | Desenvolvimento assistido por IA, com revisão e testes; o app em si não usa IA nem envia dados pra modelo nenhum. |
| 31 | Backups automatizados | 🟡 | `.bak` automático a cada salvamento + export criptografado manual. Backup em nuvem não existe de propósito (offline-first). |
| 32 | Logs seguros | ✅ | Erros genéricos, sem contas, IDs, caminhos ou dumps em log/toast. |
| 33 | Monitoramento de ameaças | 🟡 | Dependabot e issues automáticas de build; sem telemetria do app, por privacidade. |
| 34 | Resposta a incidentes | 🟡 | `SECURITY.md` com processo; canal formal só faz sentido se distribuir. |
| 35 | Notificação de incidentes | ➖/⏳ | Sem dados em servidor, não há vazamento central pra notificar. Se um dia houver servidor, definir o fluxo. |
| 36 | Testes de segurança | ✅ | Testes unitários (whitelist, validação, backup, exclusão), clippy `-D warnings`, auditoria registrada em `AUDITORIA-2026-12-15.md`. |
| 37 | Revisão de código | ✅ | Revisão em camadas a cada leva, seguindo o blueprint de segurança. |
| 38 | Privilégios administrativos | ✅ | Roda sem admin; instalador NSIS por usuário (`currentUser`); capabilities mínimas. |
| 39 | Gestão de vulnerabilidades | ✅ | Dependabot + `SECURITY.md` + lockfiles. |
| 40 | Auditoria de conformidade | ✅ | Este documento. Revisar de novo se o app for distribuído, cobrado ou ganhar servidor. |

## Freefall (print 3) — avaliado e fora do escopo

O Freefall é um agente de voz/tela pra macOS (alternativa
open-source ao OpenAI Skydive), produto novo e sem assinatura
digital, que pede acesso a tela e microfone. Não foi integrado
nem instalado: é outro produto, não ajuda um organizador local de
contas no Windows e ampliaria muito a superfície de risco
(captura de tela/áudio) contra o blueprint de privacidade deste
projeto. Se um dia fizer sentido, é projeto separado, com
avaliação própria.
