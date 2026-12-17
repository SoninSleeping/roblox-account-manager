# Privacidade

Última atualização: 2026-12-16 · Versão do app: 0.6.1

Este é um aplicativo pessoal e local de organização de contas de
Roblox. Ele foi feito pra guardar o mínimo possível — e só no seu
computador.

## O que fica salvo, e onde

Só no seu PC, na pasta de dados do app: `accounts.json` guarda
username, display name, ID público, avatar, grupo, papel/aparelho,
favorito, último uso e anotações; `account-browser-profiles/`
guarda perfis independentes do Edge/Chrome, incluindo os cookies
de sessão que o próprio navegador usa para manter você conectado.
O gerenciador não lê nem copia esses cookies. Nada disso sai da
máquina, exceto consultas de username público às APIs oficiais e
backups que você mesmo exportar.

## O que nunca é coletado

- Senha do Roblox ou token de autenticação.
- Leitura, extração, cópia ou envio de cookies pelo gerenciador.
- Telemetria, analytics, publicidade ou rastreadores.

Observação: o Edge/Chrome armazena cookies normalmente dentro do
perfil exclusivo de cada conta para manter a sessão. Isso é feito
pelo navegador, não pelo gerenciador; o app não inspeciona esse
conteúdo.
- Dados de outras pessoas: só entram as contas que você adicionar.

## Rede

A única comunicação externa é consultar as APIs públicas oficiais
do Roblox (`users.roblox.com` e `thumbnails.roblox.com`) pra buscar
display name, ID e avatar/skin a partir do username que você
digitou, com cache e limite de requisições. Nenhum dado seu é
enviado além desse username público.

## Backup e portabilidade

Você pode exportar todas as contas num arquivo criptografado com
senha sua (Argon2id + XChaCha20-Poly1305) e importar em outro PC.
O arquivo é seu; a senha não fica salva em lugar nenhum e, sem
ela, ninguém abre o backup — nem nós.

## Exclusão

Em Options → Sobre e privacidade → **Apagar todos os dados
locais**, o app remove contas, preferências, backups e a pasta de
perfis persistentes do navegador (incluindo as sessões que o
navegador guardou nesses perfis), com confirmação. Isso não apaga
nenhuma conta do Roblox.

## Base legal e direitos (LGPD)

O tratamento é local, feito a seu pedido e sobre dados públicos
das suas próprias contas. Acesso, correção, portabilidade e
exclusão acontecem direto no app, sem intermediário, porque não
existe servidor nem banco de dados central.

Se este app um dia for distribuído para outras pessoas, esta
página precisa ser revisada e o responsável pelo tratamento
identificado de verdade antes da distribuição.
