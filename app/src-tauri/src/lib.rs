// Backend Rust do gerenciador (v0.3.0).
// Regras permanentes: docs/SEGURANCA-BLUEPRINT.md (fronteira de
// confiança, zero trust nos inputs, whitelist de URLs, zeroize).
//
// Escopo: organizar contas localmente (só dados públicos), mostrar
// avatar/skin pública da conta, RAM/CPU do cliente oficial rodando
// neste PC, abrir/fechar o cliente oficial e backup criptografado
// dos dados do manager. Sem senha do Roblox, sem cookie de sessão,

mod logic;

use logic::{
    decrypt_backup, encrypt_backup, is_roblox_player, is_wipe_file_name, parse_accounts,
    valid_avatar_url, valid_username, validate_accounts, validate_open_url, Account,
    ResolvedAccount, MAX_ACCOUNTS_FILE_BYTES, USER_AGENT, WIPE_FILE_NAMES,
};
use serde::Serialize;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{ProcessesToUpdate, System};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, WindowEvent,
};
use zeroize::Zeroizing;

#[derive(Serialize)]
pub struct ProcessStats {
    pub pid: u32,
    pub name: String,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
}

// ------------------------------------------------------------------
// Persistência (escrita atômica + .bak)
// ------------------------------------------------------------------

fn accounts_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "sem pasta de dados do app".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|_| "não consegui criar a pasta de dados".to_string())?;
    Ok(dir.join("accounts.json"))
}

#[tauri::command]
fn load_accounts(app: tauri::AppHandle) -> Result<Vec<Account>, String> {
    let file = accounts_file(&app)?;
    if !file.exists() {
        return Ok(Vec::new());
    }
    // Teto de tamanho antes de ler: arquivo gigante/adulterado não
    // vira DoS de memória no boot.
    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    if size > MAX_ACCOUNTS_FILE_BYTES {
        return Err("arquivo de contas grande demais".into());
    }
    let raw = std::fs::read_to_string(&file)
        .map_err(|_| "não consegui ler o arquivo de contas".to_string())?;
    match parse_accounts(&raw) {
        Ok(accounts) => Ok(accounts),
        Err(main_err) => {
            // Arquivo principal corrompido: tenta a cópia .bak.
            let bak = file.with_extension("json.bak");
            if let Ok(bak_raw) = std::fs::read_to_string(&bak) {
                if let Ok(accounts) = parse_accounts(&bak_raw) {
                    return Ok(accounts);
                }
            }
            Err(main_err)
        }
    }
}

#[tauri::command]
fn save_accounts(app: tauri::AppHandle, accounts: Vec<Account>) -> Result<(), String> {
    let accounts = validate_accounts(accounts)?;
    let file = accounts_file(&app)?;
    let raw = serde_json::to_string_pretty(&accounts)
        .map_err(|_| "não consegui preparar as contas pra salvar".to_string())?;
    // Valida o JSON gerado antes de tocar no arquivo principal.
    parse_accounts(&raw)?;

    // .tmp -> fsync -> .bak -> rename: queda de energia no meio não
    // deixa o arquivo principal pela metade nem corrompido.
    let tmp = file.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|_| "não consegui escrever o arquivo de contas".to_string())?;
        f.write_all(raw.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|_| "não consegui escrever o arquivo de contas".to_string())?;
    }
    if file.exists() {
        let bak = file.with_extension("json.bak");
        let _ = std::fs::copy(&file, &bak);
    }
    std::fs::rename(&tmp, &file)
        .map_err(|_| "não consegui finalizar o salvamento das contas".to_string())
}

/// Exclusão de dados (LGPD): apaga os arquivos locais do manager.
/// Segurança de caminho: a pasta vem do Tauri (app_data_dir), os
/// nomes são constantes validadas contra a whitelist e cada alvo
/// precisa ser arquivo regular direto nessa pasta — symlink ou
/// subpasta com o mesmo nome não é removido.
#[tauri::command]
fn wipe_local_data(app: tauri::AppHandle) -> Result<usize, String> {
    let file = accounts_file(&app)?;
    let dir = file
        .parent()
        .ok_or_else(|| "pasta de dados inválida".to_string())?
        .to_path_buf();
    let mut removed = 0usize;
    for name in WIPE_FILE_NAMES {
        if !is_wipe_file_name(name) {
            continue;
        }
        let target = dir.join(name);
        if target.parent() != Some(dir.as_path()) {
            continue;
        }
        match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_file() => {
                std::fs::remove_file(&target)
                    .map_err(|_| "não consegui apagar os dados locais".to_string())?;
                removed += 1;
            }
            Ok(_) => {}  // symlink/pasta com esse nome: não toca
            Err(_) => {} // não existe: nada a apagar
        }
    }
    Ok(removed)
}

// ------------------------------------------------------------------
// Avatar / dados públicos (APIs oficiais, hosts fixos no código)
// ------------------------------------------------------------------

#[tauri::command]
async fn resolve_account(username: String) -> Result<ResolvedAccount, String> {
    tauri::async_runtime::spawn_blocking(move || resolve_account_blocking(username))
        .await
        .map_err(|_| "tarefa interrompida".to_string())?
}

// Cache de avatar (10 min) + cooldown entre chamadas: protege a
// API pública de martelada (HTTP 429) e economiza banda/CPU.
static RESOLVE_CACHE: Mutex<Option<std::collections::HashMap<String, (Instant, ResolvedAccount)>>> =
    Mutex::new(None);
static LAST_RESOLVE: Mutex<Option<Instant>> = Mutex::new(None);
const RESOLVE_CACHE_TTL: Duration = Duration::from_secs(600);
const RESOLVE_COOLDOWN: Duration = Duration::from_millis(350);

fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(429, _) => {
            "o Roblox pediu pra esperar um pouco (limite de requisições); tenta de novo já já"
                .into()
        }
        ureq::Error::Status(_, _) => "o Roblox recusou a consulta agora; tenta de novo".into(),
        ureq::Error::Transport(_) => {
            "sem conexão com o Roblox (confere a internet e tenta de novo)".into()
        }
    }
}

fn resolve_account_blocking(username: String) -> Result<ResolvedAccount, String> {
    let username = username.trim().to_string();
    if !valid_username(&username) {
        return Err("username inválido (3-20 caracteres: letras, números ou _)".into());
    }
    let cache_key = username.to_lowercase();
    if let Ok(cache) = RESOLVE_CACHE.lock() {
        if let Some((at, hit)) = cache.as_ref().and_then(|m| m.get(&cache_key)) {
            if at.elapsed() < RESOLVE_CACHE_TTL {
                return Ok(hit.clone());
            }
        }
    }
    // Cooldown global entre consultas reais à API.
    if let Ok(mut last) = LAST_RESOLVE.lock() {
        if let Some(at) = *last {
            let elapsed = at.elapsed();
            if elapsed < RESOLVE_COOLDOWN {
                std::thread::sleep(RESOLVE_COOLDOWN - elapsed);
            }
        }
        *last = Some(Instant::now());
    }
    // ureq com rustls: só URLs https hardcoded abaixo (hosts fixos,
    // sem input do usuário na URL além do username validado no corpo
    // JSON e do user_id u64 na query) — equivalente prático ao
    // https_only, com binário menor que reqwest.
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent(USER_AGENT)
        .build();

    // 1) username -> user id + display name (API pública oficial).
    let resp: serde_json::Value = agent
        .post("https://users.roblox.com/v1/usernames/users")
        .send_json(serde_json::json!({
            "usernames": [username.clone()],
            "excludeBannedUsers": false
        }))
        .map_err(http_error)?
        .into_json()
        .map_err(|_| "resposta inesperada do Roblox".to_string())?;
    let entry = resp
        .get("data")
        .and_then(|d| d.get(0))
        .ok_or_else(|| "conta não encontrada no Roblox".to_string())?;
    let user_id = entry
        .get("id")
        .and_then(|v| v.as_u64())
        .ok_or("resposta do Roblox sem user id")?;
    // Nome vindo da API também é input não confiável: valida antes
    // de devolver pro frontend/persistência.
    let resolved_name = entry
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|n| valid_username(n))
        .unwrap_or(&username)
        .to_string();
    let display_name = entry
        .get("displayName")
        .and_then(|v| v.as_str())
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(60)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty());

    // 2) avatar headshot público (a skin da conta). user_id é u64
    // validado acima — nada de concatenar texto cru na URL.
    let thumb_url = format!(
        "https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={user_id}&size=150x150&format=Png&isCircular=false"
    );
    let avatar_url = agent
        .get(&thumb_url)
        .call()
        .ok()
        .and_then(|r| r.into_json::<serde_json::Value>().ok())
        .and_then(|v| {
            v.get("data")
                .and_then(|d| d.get(0))
                .and_then(|e| e.get("imageUrl"))
                .and_then(|u| u.as_str())
                .map(|s| s.to_string())
        })
        .filter(|u| valid_avatar_url(u));

    let resolved = ResolvedAccount {
        username: resolved_name,
        display_name,
        user_id,
        avatar_url,
    };
    if let Ok(mut cache) = RESOLVE_CACHE.lock() {
        cache
            .get_or_insert_with(Default::default)
            .insert(cache_key, (Instant::now(), resolved.clone()));
    }
    Ok(resolved)
}

// ------------------------------------------------------------------
// Cliente oficial: monitorar, abrir, fechar
// ------------------------------------------------------------------

/// RAM/CPU dos processos do cliente oficial rodando neste PC.
/// É só leitura/monitoramento — não limita, não injeta, não altera
/// o processo.
#[tauri::command]
async fn roblox_process_stats() -> Vec<ProcessStats> {
    tauri::async_runtime::spawn_blocking(roblox_process_stats_blocking)
        .await
        .unwrap_or_default()
}

fn roblox_process_stats_blocking() -> Vec<ProcessStats> {
    let mut system = System::new_all();
    // CPU% é calculado pela diferença entre duas leituras; sem a
    // segunda leitura o número vem zerado/errado.
    system.refresh_processes(ProcessesToUpdate::All, true);
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_processes(ProcessesToUpdate::All, true);

    system
        .processes()
        .values()
        .filter(|p| is_roblox_player(&p.name().to_string_lossy()))
        .map(|p| ProcessStats {
            pid: p.pid().as_u32(),
            name: p.name().to_string_lossy().into_owned(),
            memory_bytes: p.memory(),
            cpu_percent: p.cpu_usage(),
        })
        .collect()
}

/// Fecha o cliente oficial (só o executável oficial exato,
/// conferido aqui no Rust). Retorna quantos fechou.
#[tauri::command]
async fn close_roblox() -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(close_roblox_blocking)
        .await
        .map_err(|_| "tarefa interrompida".to_string())?
}

fn close_roblox_blocking() -> Result<usize, String> {
    let mut system = System::new_all();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let mut closed = 0usize;
    for process in system.processes().values() {
        if is_roblox_player(&process.name().to_string_lossy()) && process.kill() {
            closed += 1;
        }
    }
    Ok(closed)
}

/// Abre o cliente oficial (opcionalmente direto num jogo pelo
/// PlaceId). Quem está logado é quem o próprio Roblox mantém na
/// sessão dele; o manager não faz login por ninguém.
#[tauri::command]
fn open_roblox(place_id: Option<String>) -> Result<(), String> {
    let raw = match place_id {
        Some(id) => {
            // PlaceId estritamente numérico (u64), com teto de tamanho.
            let id = id.trim();
            if id.is_empty() || id.len() > 20 || !id.chars().all(|c| c.is_ascii_digit()) {
                return Err("PlaceId precisa ser só números".into());
            }
            let place: u64 = id.parse().map_err(|_| "PlaceId inválido".to_string())?;
            format!("roblox://placeId={place}")
        }
        None => "https://www.roblox.com/home".to_string(),
    };
    // Whitelist com parser oficial antes de qualquer abertura externa.
    // A URL final vem do parser e não contém espaços nem metacaracteres
    // de shell (&, |, ", ^): os únicos valores possíveis são o host
    // fixo acima ou roblox://placeId=<u64>, então o `cmd /C start`
    // não tem superfície de injeção de argumento.
    let url = validate_open_url(&raw)?.to_string();

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", &url]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&url);
        c
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&url);
        c
    };

    cmd.spawn()
        .map(|_| ())
        .map_err(|_| "não consegui abrir o Roblox oficial".to_string())
}

// ------------------------------------------------------------------
// Backup criptografado (Argon2id + XChaCha20-Poly1305)
// A senha é só do backup, escolhida pelo usuário e nunca salva.
// ------------------------------------------------------------------

#[tauri::command]
async fn export_backup(password: String, accounts: Vec<Account>) -> Result<String, String> {
    // A senha atravessa o IPC como String comum (limite do Tauri);
    // daqui em diante ela só vive em buffer zeroizado.
    let password = Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || encrypt_backup(&password, accounts))
        .await
        .map_err(|_| "tarefa de backup interrompida".to_string())?
}

#[tauri::command]
async fn import_backup(password: String, content: String) -> Result<Vec<Account>, String> {
    let password = Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || decrypt_backup(&password, &content))
        .await
        .map_err(|_| "tarefa de backup interrompida".to_string())?
}

// ------------------------------------------------------------------
// Janela + bandeja (tray)
// ------------------------------------------------------------------

fn show_main(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // Fechar a janela minimiza pra bandeja; sair de verdade é
            // pelo menu da bandeja.
            if let Some(window) = app.get_webview_window("main") {
                let win = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win.hide();
                    }
                });
            }

            let abrir = MenuItem::with_id(app, "abrir", "Abrir", true, None::<&str>)?;
            let sair = MenuItem::with_id(app, "sair", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&abrir, &sair])?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("Roblox Account Manager")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "abrir" => show_main(app),
                    "sair" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_accounts,
            save_accounts,
            wipe_local_data,
            resolve_account,
            roblox_process_stats,
            close_roblox,
            open_roblox,
            export_backup,
            import_backup
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Tauri");
}
