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
