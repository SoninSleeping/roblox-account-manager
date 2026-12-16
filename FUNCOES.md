# Inventário de funções — projeto original + prints do Real

Conferido em 2026-12-15 na tabela de Features do README do
ic3w0lf22/Roblox-Account-Manager (inteira, incluindo o fim da tabela)
e nos prints do Real que o Kaio mandou. Pedido dele: todas as que
forem possíveis.

Legenda: ✅ entra · 🟡 entra adaptado (versão oficial/segura) ·
❌ não entra.

## Do projeto original (RAM)

| Função original | Status | Como fica aqui |
| --- | --- | --- |
| Account Encryption | ✅ | Dados do manager criptografados localmente |
| Password Encryption | ✅ | Senha mestra tua (Argon2id + XChaCha20-Poly1305) |
| Multi Roblox | 🟡 | Várias sessões em perfis de navegador separados; múltiplos clientes simultâneos continuam fora |
| Load Region (servidor) | 🟡 | Info pública do servidor quando a API der; sem conta logada por trás |
| Server List | ✅ | Servidores públicos de um PlaceId, com jogadores e ping |
| Join Small Servers | 🟡 | Ordenar por menos jogadores e entrar pelo link oficial |
| Account Utilities | 🟡 | Abrir as configurações oficiais da conta; não troco senha/email por programa |
| Account Sorting | ✅ | Arrastar para ordenar + ordenar por nome/último uso |
| Account Grouping | ✅ | Grupos de contas com filtro |
| Group Sorting | ✅ | Ordem dos grupos configurável |
| Games List | 🟡 | Busca de jogos pela API pública |
| Favorite Games | ✅ | Favoritos locais por PlaceId |
| Recent Games | ✅ | Recentes locais |
| Open Browser | ✅ | Perfil persistente exclusivo por conta; login manual oficial e sessão mantida pelo navegador |
| Join VIP Servers | 🟡 | Abrir link de servidor privado que tu colar; não gero link |
| Shuffle JobId | ❌ | Ferramenta de espalhar alts, fora |
| Save PlaceId & JobId por conta | 🟡 | PlaceId favorito por conta; JobId só como anotação |
| Player Finder | ❌ | Rastrear onde outra pessoa está jogando, fora |
| Universe Viewer | ✅ | Dados públicos do universo do jogo |
| Outfit Viewer | 🟡 | Ver outfit público; não visto a roupa na conta (exige sessão) |
| Sort by Usage Date / dots de idade | ✅ | Último uso no card + indicador de conta parada |
| Close Roblox Beta / Watcher | 🟡 | Botão fechar o cliente oficial + monitor de processo |
| Prevent Duplicate Instances | ❌ | Depende de multi-instância/BrowserTrackerID, fora |
| Save Passwords | ❌ | Senha do Roblox não é guardada (usar gerenciador de senhas) |
| Themes | ✅ | Editor de tema: cor de destaque e fundo |
| Developer Mode | 🟡 | Página de logs/diagnóstico; sem funções escondidas perigosas |
| Local Web API | ❌ | Servidor local controlando contas é risco demais para a v1 |
| Account Control | ❌ | Controle in-game via executor/Lua, fora |
| Import Cookies | ❌ | Cookie de sessão não entra no app |
| FPS Unlocker | 🟡 | Sem editar ClientAppSettings/FFlags; usar a opção oficial de FPS do cliente |
| Bulk User Importing | 🟡 | Importar lista de usernames; sem user:pass e sem cookies |
| Automatic Connection Loss Detection | 🟡 | Monitor avisa se o cliente fechar/travar; fechar é manual |
| Automatic Cookie Refresh | ❌ | Fora, junto com cookie |
| Join Group (várias contas) | 🟡 | Abrir a página oficial do grupo; entrar em massa com alts, fora |
| Auto Relaunch (AFK kick) | ❌ | Fugir de kick AFK/executor, fora |
| Quick Log In | 🟡 | Atalho para o fluxo oficial de entrada rápida; não gero código de sessão guardada |
| AI Captcha Assistance | ❌ | Resolver captcha por API, fora |
| Copy rbx-player link / Get Auth Ticket | ❌ | É o link que entrega a conta, fora |
| Backup do AccountData | ✅ | Export/import criptografado com senha |

## Dos prints do Real

| Função do print | Status | Como fica aqui |
| --- | --- | --- |
| Card com RAM/CPU e conta rodando | ✅ | Leitura do processo oficial via Rust/sysinfo |
| Bandeira/região no card | 🟡 | Etiqueta manual de região/idioma por conta |
| Installation | 🟡 | Mostrar cliente detectado/versão e abrir download oficial |
| Groups / Games na sidebar | ✅ | Telas próprias no protótipo v3 |
| HWID Spoofer | ❌ | Fora |
| Generator | ❌ | Gerador de contas, fora |
| Add multiple accounts | 🟡 | Vários usernames de uma vez, sem senha |
| More methods (login) | ❌ | Métodos por cookie/token, fora |
| Export/Import backup `.realbackup` | ✅ | Mesmo conceito, formato nosso criptografado |
| Auto graphics / Unlimited FPS / Target framerate | 🟡 | Orientação/atalho pras opções oficiais do cliente, sem FFlags |
| Limit client memory / default limit | ❌ | Cap de RAM por cliente, fora (e não funciona como parece) |
| Lower background clients | ❌ | Pressupõe vários clientes rodando, fora |
| Roblox System Tray | ✅ | Minimizar o manager para a bandeja |
| Roblox volume | 🟡 | Volume da sessão de áudio no Windows, fase posterior |
| Multi-launch / Join Delay / Recover crashed | ❌ | Fora |
| Encryption + Change Password | ✅ | Senha mestra dos dados locais |

## Resumo

Entram, direto ou adaptadas, todas as funções de organização,
visualização pública, monitoramento e conveniência oficial.
Ficam de fora só as que dependem de cookie/senha guardada,
multi-instância, executor, captcha ou rastreio de terceiros.
