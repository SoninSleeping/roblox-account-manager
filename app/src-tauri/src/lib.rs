// Backend Rust do gerenciador (v0.6.1).
// Regras permanentes: docs/SEGURANCA-BLUEPRINT.md (fronteira de
// confiança, zero trust nos inputs, whitelist de URLs, zeroize).
//
// Escopo: organizar contas localmente (só dados públicos), mostrar
// avatar/skin pública da conta, RAM/CPU do cliente oficial rodando
// neste PC, abrir/fechar o cliente oficial e backup criptografado
// dos dados do manager. Sem senha do Roblox, sem cookie de sessão,

mod logic;
mod multi_instance;

use logic::{
    account_profile_rel_path, browser_destination, browser_profile_dir, decrypt_backup,
    encrypt_backup, filter_servers, is_roblox_player, is_wipe_file_name, official_page_url,
    parse_accounts, parse_place_id, parse_state, parse_trending_games, parse_vip_link,
    sanitize_api_text, sanitize_created, valid_avatar_url, valid_game_instance_id, valid_link_code,
    valid_username, validate_accounts, validate_browser_choice, validate_open_url,
    validate_search_query, validate_state, Account, AppState, BackupContents, GameEntry,
    GamePlaying, ResolvedAccount, ServerEntry, MAX_ACCOUNTS_FILE_BYTES, USER_AGENT,
    WIPE_FILE_NAMES,
};
use serde::Serialize;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{ProcessesToUpdate, System};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, PhysicalPosition, PhysicalSize, WindowEvent,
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

    write_atomic(&file, &raw)
}

/// Escrita atômica: .tmp -> fsync -> .bak -> rename. Queda de
/// energia no meio não deixa o arquivo principal pela metade.
fn write_atomic(file: &std::path::Path, raw: &str) -> Result<(), String> {
    let tmp = file.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|_| "não consegui escrever o arquivo local".to_string())?;
        f.write_all(raw.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|_| "não consegui escrever o arquivo local".to_string())?;
    }
    if file.exists() {
        let _ = std::fs::copy(file, file.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, file).map_err(|_| "não consegui finalizar o salvamento".to_string())
}

fn state_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "sem pasta de dados do app".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|_| "não consegui criar a pasta de dados".to_string())?;
    Ok(dir.join("app-state.json"))
}

// Fechar pra bandeja é preferência do usuário (settings); o handler
// da janela lê daqui, atualizado a cada load/save de estado.
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);

#[tauri::command]
fn load_state(app: tauri::AppHandle) -> Result<AppState, String> {
    let file = state_file(&app)?;
    let state = if !file.exists() {
        AppState::default()
    } else {
        let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        if size > MAX_ACCOUNTS_FILE_BYTES {
            return Err("arquivo de preferências grande demais".into());
        }
        let raw = std::fs::read_to_string(&file)
            .map_err(|_| "não consegui ler as preferências".to_string())?;
        match parse_state(&raw) {
            Ok(st) => st,
            Err(e) => {
                let bak = file.with_extension("json.bak");
                match std::fs::read_to_string(&bak)
                    .ok()
                    .and_then(|r| parse_state(&r).ok())
                {
                    Some(st) => st,
                    None => return Err(e),
                }
            }
        }
    };
    let state = validate_state(state)?;
    CLOSE_TO_TRAY.store(state.settings.close_to_tray, Ordering::Relaxed);
    Ok(state)
}

#[tauri::command]
fn save_state(app: tauri::AppHandle, mut state: AppState) -> Result<AppState, String> {
    // Geometria da janela: o valor em disco (gravado pelo handler
    // de resize/move) vence o que o frontend mandou, pra um save
    // de preferência não reverter o tamanho/posição lembrados.
    if let Ok(raw) = std::fs::read_to_string(state_file(&app)?) {
        if let Ok(disk) = parse_state(&raw) {
            state.settings.window_width = disk.settings.window_width;
            state.settings.window_height = disk.settings.window_height;
            state.settings.window_x = disk.settings.window_x;
            state.settings.window_y = disk.settings.window_y;
            state.settings.window_maximized = disk.settings.window_maximized;
        }
    }
    let state = validate_state(state)?;
    let raw = serde_json::to_string_pretty(&state)
        .map_err(|_| "não consegui preparar as preferências".to_string())?;
    parse_state(&raw)?;
    write_atomic(&state_file(&app)?, &raw)?;
    CLOSE_TO_TRAY.store(state.settings.close_to_tray, Ordering::Relaxed);
    Ok(state)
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
    // Perfis persistentes por conta (account-browser-profiles/)
    // guardam as sessões oficiais que o navegador mantém. Filho
    // fixo da pasta de dados; só remove diretório real, nunca
    // segue symlink com esse nome. (Aproveitado da v0.5.0-dev.)
    let profiles = dir.join("account-browser-profiles");
    if let Ok(meta) = std::fs::symlink_metadata(&profiles) {
        if meta.file_type().is_dir() && std::fs::remove_dir_all(&profiles).is_ok() {
            removed += 1;
        }
    }
    CLOSE_TO_TRAY.store(true, Ordering::Relaxed);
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

fn fetch_avatar_url(agent: &ureq::Agent, user_id: u64) -> Option<String> {
    // user_id é u64 validado — nada de concatenar texto cru na URL.
    let thumb_url = format!(
        "https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={user_id}&size=150x150&format=Png&isCircular=false"
    );
    agent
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
        .filter(|u| valid_avatar_url(u))
}

fn fetch_count(agent: &ureq::Agent, url: &str) -> Option<u64> {
    agent
        .get(url)
        .call()
        .ok()
        .and_then(|r| r.into_json::<serde_json::Value>().ok())
        .and_then(|v| v.get("count").and_then(|c| c.as_u64()))
}

/// Saúde pública da conta (sem login, só API pública oficial):
/// banida/desativada, criação, amigos/seguidores públicos.
/// Melhor esforço: campo que falhar vem None, sem derrubar o resto.
fn fetch_public_health(
    agent: &ureq::Agent,
    user_id: u64,
) -> (bool, Option<String>, Option<u64>, Option<u64>) {
    let profile = agent
        .get(&format!("https://users.roblox.com/v1/users/{user_id}"))
        .call()
        .ok()
        .and_then(|r| r.into_json::<serde_json::Value>().ok());
    let banned = profile
        .as_ref()
        .and_then(|v| v.get("isBanned"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let created = profile
        .as_ref()
        .and_then(|v| v.get("created"))
        .and_then(|v| v.as_str())
        .and_then(sanitize_created);
    let friends = fetch_count(
        agent,
        &format!("https://friends.roblox.com/v1/users/{user_id}/friends/count"),
    );
    let followers = fetch_count(
        agent,
        &format!("https://friends.roblox.com/v1/users/{user_id}/followers/count"),
    );
    (banned, created, friends, followers)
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

    // 2) avatar headshot público (a skin da conta) + saúde pública.
    let avatar_url = fetch_avatar_url(&agent, user_id);
    let (banned, created, friends_count, followers_count) = fetch_public_health(&agent, user_id);

    let resolved = ResolvedAccount {
        username: resolved_name,
        display_name,
        user_id,
        avatar_url,
        banned,
        created,
        friends_count,
        followers_count,
    };
    if let Ok(mut cache) = RESOLVE_CACHE.lock() {
        let map = cache.get_or_insert_with(Default::default);
        // Teto simples: cache não cresce sem limite numa sessão longa.
        if map.len() > 1000 {
            map.clear();
        }
        map.insert(cache_key, (Instant::now(), resolved.clone()));
    }
    Ok(resolved)
}

/// Atualiza a conta pelo user_id salvo (não pelo username): é assim
/// que username/display name mudados são detectados — o ID é o
/// mesmo, o nome atual vem da API pública. Também traz banida/
/// desativada, criação e contagens públicas. Sem login, sem sessão.
#[tauri::command]
async fn account_health(user_id: u64) -> Result<ResolvedAccount, String> {
    tauri::async_runtime::spawn_blocking(move || account_health_blocking(user_id))
        .await
        .map_err(|_| "tarefa interrompida".to_string())?
}

fn account_health_blocking(user_id: u64) -> Result<ResolvedAccount, String> {
    if user_id == 0 {
        return Err("user id inválido".into());
    }
    // Mesmo cooldown global das consultas de conta (anti-429).
    if let Ok(mut last) = LAST_RESOLVE.lock() {
        if let Some(at) = *last {
            let elapsed = at.elapsed();
            if elapsed < RESOLVE_COOLDOWN {
                std::thread::sleep(RESOLVE_COOLDOWN - elapsed);
            }
        }
        *last = Some(Instant::now());
    }
    let agent = http_agent();
    let profile: serde_json::Value = agent
        .get(&format!("https://users.roblox.com/v1/users/{user_id}"))
        .call()
        .map_err(http_error)?
        .into_json()
        .map_err(|_| "resposta inesperada do Roblox".to_string())?;
    let username = profile
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|n| valid_username(n))
        .ok_or("resposta do Roblox sem username válido")?
        .to_string();
    let display_name = profile
        .get("displayName")
        .and_then(|v| v.as_str())
        .map(|s| sanitize_api_text(s, 60))
        .filter(|s| !s.is_empty());
    let banned = profile
        .get("isBanned")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let created = profile
        .get("created")
        .and_then(|v| v.as_str())
        .and_then(sanitize_created);
    let friends_count = fetch_count(
        &agent,
        &format!("https://friends.roblox.com/v1/users/{user_id}/friends/count"),
    );
    let followers_count = fetch_count(
        &agent,
        &format!("https://friends.roblox.com/v1/users/{user_id}/followers/count"),
    );
    Ok(ResolvedAccount {
        username,
        display_name,
        user_id,
        avatar_url: fetch_avatar_url(&agent, user_id),
        banned,
        created,
        friends_count,
        followers_count,
    })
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
            let place = parse_place_id(&id)?;
            format!("roblox://placeId={place}")
        }
        None => "https://www.roblox.com/home".to_string(),
    };
    let url = validate_open_url(&raw)?.to_string();
    open_url_validated(&url)
}

/// Abre URL já validada pela whitelist. No Windows usa rundll32
/// (processo direto, sem shell): URL com & (servidor/VIP) não vira
/// separador de comando como viraria num `cmd /C start`.
fn open_url_validated(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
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
        .map_err(|_| "não consegui abrir o link oficial".to_string())
}

/// Entra num jogo/servidor específico. IDs validados no Rust e URL
/// remontada aqui — nenhum texto cru do frontend vira argumento.
#[tauri::command]
fn join_game(
    place_id: String,
    game_instance_id: Option<String>,
    link_code: Option<String>,
) -> Result<(), String> {
    let place = parse_place_id(&place_id)?;
    let mut raw = format!("roblox://placeId={place}");
    if let Some(id) = game_instance_id {
        if !valid_game_instance_id(&id) {
            return Err("servidor inválido".into());
        }
        raw.push_str(&format!("&gameInstanceId={id}"));
    }
    if let Some(code) = link_code {
        if !valid_link_code(&code) {
            return Err("código de servidor privado inválido".into());
        }
        raw.push_str(&format!("&linkCode={code}"));
    }
    let url = validate_open_url(&raw)?.to_string();
    open_url_validated(&url)
}

/// Join VIP: link oficial colado, parseado e remontado no Rust.
#[tauri::command]
fn join_vip_link(link: String) -> Result<(), String> {
    if link.len() > 500 {
        return Err("link longo demais".into());
    }
    let (place, code) = parse_vip_link(&link)?;
    join_game(place.to_string(), None, Some(code))
}

/// Página oficial fixa ("login" ou "home") no navegador padrão.
/// URL constante no Rust; o login é digitado pela pessoa na página
/// oficial e a sessão fica com o próprio Roblox/navegador.
#[tauri::command]
fn open_official_page(page: String) -> Result<(), String> {
    let raw = official_page_url(page.trim())?;
    let url = validate_open_url(raw)?.to_string();
    open_url_validated(&url)
}

/// Executáveis conhecidos do Edge/Chrome no Windows, por navegador
/// e em ordem de preferência. Caminhos fixos montados de variáveis
/// do sistema — nenhum caminho vem do frontend.
#[cfg(target_os = "windows")]
fn browser_candidates() -> Vec<(&'static str, PathBuf)> {
    let mut out: Vec<(&'static str, PathBuf)> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(var) {
            out.push((
                "edge",
                PathBuf::from(&base)
                    .join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
            ));
            out.push((
                "chrome",
                PathBuf::from(&base)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
            ));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push((
            "chrome",
            PathBuf::from(&local)
                .join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe"),
        ));
        out.push((
            "edge",
            PathBuf::from(&local)
                .join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe"),
        ));
    }
    out
}

/// Abre a conta no perfil persistente dela (Edge ou Chrome,
/// caminhos fixos, sem shell, argumentos em array), direto no
/// destino pedido: página inicial, login oficial ou página do
/// jogo. Regra central da v0.5.0: cada conta tem seu perfil com a
/// sessão guardada pelo próprio navegador — várias contas podem
/// ficar logadas em perfis separados, e o Jogar abre a página do
/// jogo no perfil da conta escolhida pra o Play de lá iniciar o
/// Player nela (um Player por vez). O app nunca lê, copia ou
/// guarda cookie/senha/sessão — só lança o navegador.
/// `browser`: "auto" (Edge, depois Chrome), "edge" ou "chrome"
/// (escolha lembrada nas settings); se o escolhido não existir,
/// erro claro pra UI oferecer o automático.
#[tauri::command]
fn open_account_browser(
    app: tauri::AppHandle,
    username: String,
    destination: Option<String>,
    place_id: Option<String>,
    browser: Option<String>,
) -> Result<(), String> {
    let profile = browser_profile_dir(username.trim())?;
    let place = match place_id {
        Some(raw) => Some(parse_place_id(&raw)?),
        None => None,
    };
    let dest = browser_destination(destination.as_deref().unwrap_or("home"), place)?;
    let url = validate_open_url(&dest)?.to_string();
    let choice = validate_browser_choice(browser.as_deref().unwrap_or("auto"))?;
    #[cfg(target_os = "windows")]
    {
        // Resolve o navegador REAL (no automático, Edge depois
        // Chrome) — a pasta do perfil leva o nome dele, nunca
        // "auto", pra sessão não misturar motores diferentes.
        let (kind, exe) = browser_candidates()
            .into_iter()
            .find(|(kind, path)| (choice == "auto" || *kind == choice) && path.is_file())
            .ok_or_else(|| match choice.as_str() {
                "edge" => "Microsoft Edge não encontrado neste PC".to_string(),
                "chrome" => "Google Chrome não encontrado neste PC".to_string(),
                _ => "Edge/Chrome não encontrado neste PC".to_string(),
            })?;
        // --user-data-dir próprio por conta dentro dos dados do
        // app (aproveitado da v0.5.0-dev do Kaio): isolamento
        // total, sem tocar nos perfis pessoais do navegador, e o
        // wipe consegue apagar os perfis junto com o resto.
        let mut profile_root = app
            .path()
            .app_data_dir()
            .map_err(|_| "sem pasta de dados do app".to_string())?;
        for part in account_profile_rel_path(kind, username.trim())? {
            profile_root.push(part);
        }
        let _ = profile;
        std::fs::create_dir_all(&profile_root)
            .map_err(|_| "não consegui preparar o perfil persistente da conta".to_string())?;
        std::process::Command::new(exe)
            .arg(format!("--user-data-dir={}", profile_root.display()))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg(&url)
            .spawn()
            .map_err(|_| "não consegui abrir o perfil da conta no navegador".to_string())?;
        // Marcador de "perfil já lançado" pro indicador honesto;
        // falhar aqui não desfaz a abertura.
        let _ = std::fs::write(profile_root.join(".manager-profile"), b"profile-launched");
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, profile, url, choice);
        Err("perfil de navegador por conta só no Windows".into())
    }
}

/// Indicador honesto de perfil: só confere se o marcador de
/// perfil lançado existe na pasta do perfil da conta (existência
/// de arquivo, sem ler conteúdo, cookie ou sessão). Existir quer
/// dizer "perfil já foi aberto" — não promete sessão válida; quem
/// confirma o login é a marcação manual do usuário na UI.
#[tauri::command]
fn account_profile_status(
    app: tauri::AppHandle,
    username: String,
    browser: Option<String>,
) -> Result<bool, String> {
    for path in profile_paths(&app, &username, browser)? {
        if path.join(".manager-profile").is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn profile_paths(
    app: &tauri::AppHandle,
    username: &str,
    browser: Option<String>,
) -> Result<Vec<PathBuf>, String> {
    let _ = browser_profile_dir(username.trim())?;
    let choice = validate_browser_choice(browser.as_deref().unwrap_or("auto"))?;
    let base = app
        .path()
        .app_data_dir()
        .map_err(|_| "sem pasta de dados do app".to_string())?;
    let kinds: &[&str] = match choice.as_str() {
        "edge" => &["edge"],
        "chrome" => &["chrome"],
        _ => &["edge", "chrome"],
    };
    let mut out = Vec::new();
    for kind in kinds {
        let mut path = base.clone();
        for part in account_profile_rel_path(kind, username.trim())? {
            path.push(part);
        }
        out.push(path);
    }
    Ok(out)
}

/// Tamanho em disco do perfil da conta: só metadados (tamanhos de
/// arquivo), sem ler conteúdo — muito menos cookie/sessão. Não
/// segue symlink e tem teto de entradas visitadas.
fn dir_size_capped(root: &std::path::Path) -> u64 {
    let mut total: u64 = 0;
    let mut visited: usize = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 300_000 {
                return total;
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_dir() {
                stack.push(entry.path());
            } else if meta.file_type().is_file() {
                total = total.saturating_add(meta.len());
            }
            // symlink: não segue, não conta.
        }
    }
    total
}

#[derive(Serialize)]
pub struct ProfileInfo {
    pub exists: bool,
    pub size_bytes: u64,
}

#[tauri::command]
async fn account_profile_info(
    app: tauri::AppHandle,
    username: String,
    browser: Option<String>,
) -> Result<ProfileInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths = profile_paths(&app, &username, browser)?;
        let mut exists = false;
        let mut size: u64 = 0;
        for path in &paths {
            if let Ok(meta) = std::fs::symlink_metadata(path) {
                if meta.file_type().is_dir() {
                    exists = true;
                    size = size.saturating_add(dir_size_capped(path));
                }
            }
        }
        Ok(ProfileInfo {
            exists,
            size_bytes: size,
        })
    })
    .await
    .map_err(|_| "tarefa interrompida".to_string())?
}

/// Limpa o perfil DESTA conta (apaga a pasta dela no navegador
/// escolhido; no automático, nos dois). A sessão guardada pelo
/// navegador nela vai junto — próxima abertura pede login de novo.
/// Proteções: caminho montado só de constantes + username validado,
/// cada componente conferido sem seguir symlink, e só remove
/// diretório real dentro de account-browser-profiles/.
#[tauri::command]
async fn clear_account_profile(
    app: tauri::AppHandle,
    username: String,
    browser: Option<String>,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths = profile_paths(&app, &username, browser)?;
        let base = app
            .path()
            .app_data_dir()
            .map_err(|_| "sem pasta de dados do app".to_string())?;
        let mut removed = 0usize;
        for path in &paths {
            // Cada componente abaixo da pasta de dados precisa ser
            // diretório real — symlink em qualquer nível aborta.
            let mut cur = base.clone();
            let mut safe = true;
            if let Ok(rel) = path.strip_prefix(&base) {
                for comp in rel.components() {
                    cur.push(comp.as_os_str());
                    match std::fs::symlink_metadata(&cur) {
                        Ok(meta) if meta.file_type().is_dir() => {}
                        Ok(_) => {
                            safe = false;
                            break;
                        }
                        Err(_) => {
                            safe = false;
                            break;
                        }
                    }
                }
            } else {
                safe = false;
            }
            if !safe {
                continue;
            }
            std::fs::remove_dir_all(path).map_err(|_| {
                "não consegui apagar o perfil (fecha o navegador dessa conta e tenta de novo)"
                    .to_string()
            })?;
            removed += 1;
        }
        Ok(removed)
    })
    .await
    .map_err(|_| "tarefa interrompida".to_string())?
}

/// Atalho externo (ex.: configurações oficiais): whitelist manda.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    if url.len() > 500 {
        return Err("link longo demais".into());
    }
    let url = validate_open_url(url.trim())?;
    if url.scheme() != "https" {
        return Err("só links https do Roblox".into());
    }
    open_url_validated(url.as_str())
}

// ------------------------------------------------------------------
// Games: busca, detalhes e servidores (APIs públicas oficiais)
// ------------------------------------------------------------------

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent(USER_AGENT)
        .build()
}
static LAST_GAME_CALL: Mutex<Option<Instant>> = Mutex::new(None);
fn game_cooldown() {
    if let Ok(mut last) = LAST_GAME_CALL.lock() {
        if let Some(at) = *last {
            let e = at.elapsed();
            if e < RESOLVE_COOLDOWN {
                std::thread::sleep(RESOLVE_COOLDOWN - e);
            }
        }
        *last = Some(Instant::now());
    }
}
fn get_json(agent: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    game_cooldown();
    agent
        .get(url)
        .call()
        .map_err(http_error)?
        .into_json()
        .map_err(|_| "resposta inesperada do Roblox".to_string())
}
/// Ícones em lote; só URLs do CDN oficial sobrevivem à validação.
fn game_icons(agent: &ureq::Agent, universe_ids: &[u64]) -> std::collections::HashMap<u64, String> {
    let mut out = std::collections::HashMap::new();
    if universe_ids.is_empty() {
        return out;
    }
    let ids = universe_ids
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let url = format!("https://thumbnails.roblox.com/v1/games/icons?universeIds={ids}&size=150x150&format=Png&isCircular=false");
    if let Ok(v) = get_json(agent, &url) {
        if let Some(data) = v.get("data").and_then(|d| d.as_array()) {
            for e in data {
                if let (Some(id), Some(img)) = (
                    e.get("targetId").and_then(|x| x.as_u64()),
                    e.get("imageUrl").and_then(|x| x.as_str()),
                ) {
                    if valid_avatar_url(img) {
                        out.insert(id, img.to_string());
                    }
                }
            }
        }
    }
    out
}

#[tauri::command]
async fn search_games(query: String) -> Result<Vec<GameEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || search_games_blocking(query))
        .await
        .map_err(|_| "tarefa interrompida".to_string())?
}
fn search_games_blocking(query: String) -> Result<Vec<GameEntry>, String> {
    let agent = http_agent();
    // PlaceId direto: place -> universe -> detalhes.
    if let Ok(place) = parse_place_id(&query) {
        let v = get_json(
            &agent,
            &format!("https://apis.roblox.com/universes/v1/places/{place}/universe"),
        )?;
        let universe = v
            .get("universeId")
            .and_then(|x| x.as_u64())
            .ok_or("jogo não encontrado pra esse PlaceId")?;
        let d = get_json(
            &agent,
            &format!("https://games.roblox.com/v1/games?universeIds={universe}"),
        )?;
        let e = d
            .get("data")
            .and_then(|x| x.get(0))
            .ok_or("jogo não encontrado pra esse PlaceId")?;
        let icons = game_icons(&agent, &[universe]);
        return Ok(vec![GameEntry {
            place_id: e
                .get("rootPlaceId")
                .and_then(|x| x.as_u64())
                .unwrap_or(place),
            universe_id: Some(universe),
            name: sanitize_api_text(
                e.get("name").and_then(|x| x.as_str()).unwrap_or("Jogo"),
                120,
            ),
            icon_url: icons.get(&universe).cloned(),
            favorite: false,
            last_played: None,
            playing: e.get("playing").and_then(|x| x.as_u64()),
        }]);
    }
    // Nome: omni-search pública, query percent-encoded pelo parser.
    let q = validate_search_query(&query)?;
    let mut url = url::Url::parse("https://apis.roblox.com/search-api/omni-search")
        .map_err(|_| "busca indisponível".to_string())?;
    url.query_pairs_mut()
        .append_pair("searchQuery", &q)
        .append_pair("sessionId", "00000000-0000-0000-0000-000000000001")
        .append_pair("pageType", "all");
    let v = get_json(&agent, url.as_str())?;
    let mut games: Vec<GameEntry> = Vec::new();
    if let Some(groups) = v.get("searchResults").and_then(|x| x.as_array()) {
        for g in groups {
            if g.get("contentGroupType").and_then(|x| x.as_str()) != Some("Game") {
                continue;
            }
            if let Some(contents) = g.get("contents").and_then(|x| x.as_array()) {
                for c in contents {
                    if games.len() >= 12 {
                        break;
                    }
                    let (Some(place), Some(universe)) = (
                        c.get("rootPlaceId").and_then(|x| x.as_u64()),
                        c.get("universeId").and_then(|x| x.as_u64()),
                    ) else {
                        continue;
                    };
                    if place == 0 {
                        continue;
                    }
                    games.push(GameEntry {
                        place_id: place,
                        universe_id: Some(universe),
                        name: sanitize_api_text(
                            c.get("name").and_then(|x| x.as_str()).unwrap_or("Jogo"),
                            120,
                        ),
                        icon_url: None,
                        favorite: false,
                        last_played: None,
                        playing: c.get("playerCount").and_then(|x| x.as_u64()),
                    });
                }
            }
        }
    }
    let ids: Vec<u64> = games.iter().filter_map(|g| g.universe_id).collect();
    let icons = game_icons(&agent, &ids);
    for g in &mut games {
        if let Some(u) = g.universe_id {
            g.icon_url = icons.get(&u).cloned();
        }
    }
    Ok(games)
}

/// "Em alta agora": jogos populares da explore-api pública
/// oficial (mesma lista "Top Trending" do site, sem login).
/// Host fixo, cooldown e 429 tratado via get_json; o parse
/// seguro fica em logic::parse_trending_games (testado).
#[tauri::command]
async fn trending_games() -> Result<Vec<GameEntry>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let agent = http_agent();
        let v = get_json(
            &agent,
            "https://apis.roblox.com/explore-api/v1/get-sorts?sessionId=00000000-0000-0000-0000-000000000001&device=computer&country=all",
        )?;
        let mut games = parse_trending_games(&v);
        let ids: Vec<u64> = games.iter().filter_map(|g| g.universe_id).collect();
        let icons = game_icons(&agent, &ids);
        for g in &mut games {
            if let Some(u) = g.universe_id {
                g.icon_url = icons.get(&u).cloned();
            }
        }
        Ok(games)
    })
    .await
    .map_err(|_| "tarefa interrompida".to_string())?
}

#[tauri::command]
async fn list_servers(place_id: String) -> Result<Vec<ServerEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let place = parse_place_id(&place_id)?;
        let agent = http_agent();
        let v = get_json(
            &agent,
            &format!(
                "https://games.roblox.com/v1/games/{place}/servers/Public?sortOrder=Asc&limit=100"
            ),
        )?;
        let mut servers: Vec<ServerEntry> = Vec::new();
        if let Some(data) = v.get("data").and_then(|x| x.as_array()) {
            for e in data {
                let Some(id) = e.get("id").and_then(|x| x.as_str()) else {
                    continue;
                };
                if !valid_game_instance_id(id) {
                    continue;
                }
                servers.push(ServerEntry {
                    id: id.to_string(),
                    playing: e.get("playing").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    max_players: e.get("maxPlayers").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    ping: e.get("ping").and_then(|x| x.as_f64()).unwrap_or(0.0) as u32,
                });
            }
        }
        // Devolve até 100; filtro/ordenação fina é da UI (lógica
        // pura em logic::filter_servers, testada).
        let mut servers = filter_servers(servers, None, None, None, false);
        servers.truncate(100);
        Ok(servers)
    })
    .await
    .map_err(|_| "tarefa interrompida".to_string())?
}

/// Jogadores online dos jogos salvos, em lote (favoritos/recentes):
/// uma chamada por bloco de até 50 universes, hosts fixos, cooldown
/// e 429 tratado. IDs são u64 validados e deduplicados aqui.
#[tauri::command]
async fn refresh_games_playing(universe_ids: Vec<u64>) -> Result<Vec<GamePlaying>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if universe_ids.len() > 100 {
            return Err("jogos demais pra atualizar de uma vez".into());
        }
        let mut ids: Vec<u64> = universe_ids.into_iter().filter(|id| *id > 0).collect();
        ids.sort_unstable();
        ids.dedup();
        let agent = http_agent();
        let mut out = Vec::new();
        for chunk in ids.chunks(50) {
            let csv = chunk
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let v = get_json(
                &agent,
                &format!("https://games.roblox.com/v1/games?universeIds={csv}"),
            )?;
            if let Some(data) = v.get("data").and_then(|x| x.as_array()) {
                for e in data {
                    if let (Some(universe), Some(place)) = (
                        e.get("id").and_then(|x| x.as_u64()),
                        e.get("rootPlaceId").and_then(|x| x.as_u64()),
                    ) {
                        if place > 0 {
                            out.push(GamePlaying {
                                universe_id: universe,
                                place_id: place,
                                playing: e.get("playing").and_then(|x| x.as_u64()).unwrap_or(0),
                            });
                        }
                    }
                }
            }
        }
        Ok(out)
    })
    .await
    .map_err(|_| "tarefa interrompida".to_string())?
}

#[derive(Serialize)]
pub struct FavoriteGames {
    /// false = privacidade da conta bloqueou / exige login.
    /// A UI mostra "favoritos públicos indisponíveis nesta conta"
    /// sem erro feio — e sem tentar contornar com cookie/sessão.
    pub available: bool,
    pub games: Vec<GameEntry>,
}

/// Jogos favoritos PÚBLICOS da conta (API oficial, sem login).
/// Só dado público: se a privacidade bloquear, available=false.
#[tauri::command]
async fn account_favorite_games(user_id: u64) -> Result<FavoriteGames, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if user_id == 0 {
            return Err("user id inválido".into());
        }
        let agent = http_agent();
        game_cooldown();
        let resp = agent
            .get(&format!(
                "https://games.roblox.com/v2/users/{user_id}/favorite/games?sortOrder=Desc&limit=25"
            ))
            .call();
        let v: serde_json::Value = match resp {
            Ok(r) => r
                .into_json()
                .map_err(|_| "resposta inesperada do Roblox".to_string())?,
            Err(ureq::Error::Status(401, _)) | Err(ureq::Error::Status(403, _)) => {
                return Ok(FavoriteGames {
                    available: false,
                    games: Vec::new(),
                });
            }
            Err(e) => return Err(http_error(e)),
        };
        let mut games: Vec<GameEntry> = Vec::new();
        if let Some(data) = v.get("data").and_then(|x| x.as_array()) {
            for e in data {
                let (Some(universe), Some(place)) = (
                    e.get("id").and_then(|x| x.as_u64()),
                    e.get("rootPlace")
                        .and_then(|r| r.get("id"))
                        .and_then(|x| x.as_u64()),
                ) else {
                    continue;
                };
                if place == 0 || universe == 0 {
                    continue;
                }
                games.push(GameEntry {
                    place_id: place,
                    universe_id: Some(universe),
                    name: sanitize_api_text(
                        e.get("name").and_then(|x| x.as_str()).unwrap_or("Jogo"),
                        120,
                    ),
                    icon_url: None,
                    favorite: true,
                    last_played: None,
                    playing: e.get("playerCount").and_then(|x| x.as_u64()),
                });
                if games.len() >= 25 {
                    break;
                }
            }
        }
        let ids: Vec<u64> = games.iter().filter_map(|g| g.universe_id).collect();
        let icons = game_icons(&agent, &ids);
        for g in &mut games {
            if let Some(u) = g.universe_id {
                g.icon_url = icons.get(&u).cloned();
            }
        }
        Ok(FavoriteGames {
            available: true,
            games,
        })
    })
    .await
    .map_err(|_| "tarefa interrompida".to_string())?
}

// ------------------------------------------------------------------
// Backup criptografado (Argon2id + XChaCha20-Poly1305)
// A senha é só do backup, escolhida pelo usuário e nunca salva.
// ------------------------------------------------------------------

/// Backup completo: contas + estado (settings/grupos/jogos/
/// navegador/última conta, incluindo o histórico local por conta).
/// Nunca inclui perfis de navegador nem sessões.
#[tauri::command]
async fn export_backup(
    password: String,
    accounts: Vec<Account>,
    state: Option<AppState>,
) -> Result<String, String> {
    // A senha atravessa o IPC como String comum (limite do Tauri);
    // daqui em diante ela só vive em buffer zeroizado.
    let password = Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || encrypt_backup(&password, accounts, state))
        .await
        .map_err(|_| "tarefa de backup interrompida".to_string())?
}

#[tauri::command]
async fn import_backup(password: String, content: String) -> Result<BackupContents, String> {
    let password = Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || decrypt_backup(&password, &content))
        .await
        .map_err(|_| "tarefa de backup interrompida".to_string())?
}

// ------------------------------------------------------------------
// Janela + bandeja (tray)
// ------------------------------------------------------------------

// ------------------------------------------------------------------
// Geometria da janela lembrada (settings próprias, validadas)
// ------------------------------------------------------------------

static LAST_GEOMETRY_SAVE: Mutex<Option<Instant>> = Mutex::new(None);

/// Grava tamanho/posição/maximizada no app-state.json (só esses
/// campos; o resto do estado em disco é preservado). Throttle de
/// 1s pros eventos de resize/move; `force` grava na hora (fechar).
fn persist_window_geometry(app: &tauri::AppHandle, window: &tauri::WebviewWindow, force: bool) {
    if !force {
        if let Ok(mut last) = LAST_GEOMETRY_SAVE.lock() {
            if last.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
                return;
            }
            *last = Some(Instant::now());
        }
    }
    let (Ok(size), Ok(pos)) = (window.outer_size(), window.outer_position()) else {
        return;
    };
    let maximized = window.is_maximized().unwrap_or(false);
    let Ok(file) = state_file(app) else { return };
    let mut state = std::fs::read_to_string(&file)
        .ok()
        .and_then(|raw| parse_state(&raw).ok())
        .unwrap_or_default();
    // Maximizada: mantém o tamanho "normal" anterior guardado;
    // só a flag muda (restaurar volta pro tamanho de antes).
    if !maximized {
        state.settings.window_width = Some(size.width);
        state.settings.window_height = Some(size.height);
        state.settings.window_x = Some(pos.x);
        state.settings.window_y = Some(pos.y);
    }
    state.settings.window_maximized = maximized;
    if let Ok(state) = validate_state(state) {
        if let Ok(raw) = serde_json::to_string_pretty(&state) {
            let _ = write_atomic(&file, &raw);
        }
    }
}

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
            // Preferência salva manda: fechar pra bandeja ou sair.
            let saved = load_state(app.handle().clone()).ok();
            if let Some(window) = app.get_webview_window("main") {
                // Janela lembrada: tamanho/posição/maximizada da
                // última abertura (validados em logic.rs).
                if let Some(st) = &saved {
                    let s = &st.settings;
                    if let (Some(w), Some(h)) = (s.window_width, s.window_height) {
                        let _ = window.set_size(PhysicalSize::new(w, h));
                    }
                    if let (Some(x), Some(y)) = (s.window_x, s.window_y) {
                        let _ = window.set_position(PhysicalPosition::new(x, y));
                    }
                    if s.window_maximized {
                        let _ = window.maximize();
                    }
                }
                let win = window.clone();
                let handle = app.handle().clone();
                window.on_window_event(move |event| match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        persist_window_geometry(&handle, &win, true);
                        if CLOSE_TO_TRAY.load(Ordering::Relaxed) {
                            api.prevent_close();
                            let _ = win.hide();
                        } else {
                            handle.exit(0);
                        }
                    }
                    WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                        persist_window_geometry(&handle, &win, false);
                    }
                    _ => {}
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
            load_state,
            save_state,
            wipe_local_data,
            resolve_account,
            account_health,
            roblox_process_stats,
            close_roblox,
            open_roblox,
            open_official_page,
            open_account_browser,
            account_profile_status,
            account_profile_info,
            clear_account_profile,
            join_game,
            join_vip_link,
            open_link,
            search_games,
            trending_games,
            list_servers,
            refresh_games_playing,
            account_favorite_games,
            export_backup,
            import_backup,
            multi_instance::enable_multi_instance_cmd,
            multi_instance::disable_multi_instance_cmd,
            multi_instance::multi_instance_status,
            multi_instance::multi_instance_has_roblox_running
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Tauri");
}
