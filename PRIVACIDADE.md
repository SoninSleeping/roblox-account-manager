# Privacidade

Última atualização: 2026-12-16 · Versão do app: 0.3.0

Este é um aplicativo pessoal e local de organização de contas de
Roblox. Ele foi feito pra guardar o mínimo possível — e só no seu
computador.

## O que fica salvo, e onde

Só no seu PC, na pasta de dados do app (`accounts.json`, com uma
cópia `accounts.json.bak`): username, display name, ID público,
URL pública do avatar, grupo, papel/aparelho, favorito, último uso
e anotações que você escrever. Nada disso sai da máquina, exceto
se você mesmo exportar um backup.

## O que nunca é coletado

- Senha do Roblox, cookie de sessão (`.ROBLOSECURITY`) ou token.
- Telemetria, analytics, publicidade ou rastreadores.
- Cookies de qualquer tipo.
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
locais**, o app remove os arquivos locais das contas (principal,
cópia de segurança e temporário), com confirmação. Isso não apaga
nenhuma conta do Roblox.

## Base legal e direitos (LGPD)

O tratamento é local, feito a seu pedido e sobre dados públicos
das suas próprias contas. Acesso, correção, portabilidade e
exclusão acontecem direto no app, sem intermediário, porque não
existe servidor nem banco de dados central.

Se este app um dia for distribuído para outras pessoas, esta
página precisa ser revisada e o responsável pelo tratamento
identificado de verdade antes da distribuição.
