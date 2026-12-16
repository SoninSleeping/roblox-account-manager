// Backend Rust do gerenciador (v0.2.0).
//
// Escopo: organizar contas localmente (só dados públicos), mostrar
// avatar/skin pública da conta, RAM/CPU do cliente oficial rodando
// neste PC, abrir/fechar o cliente oficial e backup criptografado
// dos dados do manager. Sem senha do Roblox, sem cookie de sessão,
// sem multi-instância — login é sempre na janela oficial.

use argon2::Argon2;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, WindowEvent,
};

const MAX_ACCOUNTS: usize = 500;
const MAX_BACKUP_BYTES: usize = 5 * 1024 * 1024;
const USER_AGENT: &str = "RobloxAccountManager/0.2.0 (organizador local de contas)";

#[derive(Serialize, Deserialize, Clone)]
pub struct Account {
    pub username: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub user_id: Option<u64>,
    pub group: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_used: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Papel da conta no esquema do usuário (ex.: "Jogando · este PC",
    /// "AFK · celular"). Só organização local.
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub device: Option<String>,
    /// URL pública do avatar (skin) no CDN do Roblox (rbxcdn.com).
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Serialize)]
pub struct ProcessStats {
    pub pid: u32,
    pub name: String,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
}

#[derive(Serialize)]
pub struct ResolvedAccount {
    pub username: String,
    pub display_name: Option<String>,
    pub user_id: u64,
    pub avatar_url: Option<String>,
}

// ------------------------------------------------------------------
// Validação
// ------------------------------------------------------------------

fn valid_username(name: &str) -> bool {
    (3..=20).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with('_')
        && !name.ends_with('_')
}

fn valid_avatar_url(url: &str) -> bool {
    if url.len() > 500 || url.chars().any(|c| c.is_whitespace() || c == '"' || c == '<') {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    host == "rbxcdn.com" || host.ends_with(".rbxcdn.com")
}

fn check_len(value: &Option<String>, max: usize, field: &str) -> Result<(), String> {
    if let Some(v) = value {
        if v.chars().count() > max {
            return Err(format!("campo {field} longo demais (máx. {max})"));
        }
    }
    Ok(())
}

/// Valida limites e remove duplicadas por username (sem diferenciar
/// maiúsculas), mantendo a primeira ocorrência.
fn validate_accounts(accounts: Vec<Account>) -> Result<Vec<Account>, String> {
    if accounts.len() > MAX_ACCOUNTS {
        return Err(format!("máximo de {MAX_ACCOUNTS} contas"));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(accounts.len());
    for a in accounts {
        if !valid_username(&a.username) {
            return Err(format!("username inválido: {}", a.username));
        }
        if a.group.chars().count() > 40 {
            return Err("nome de grupo longo demais (máx. 40)".into());
        }
        check_len(&a.display_name, 60, "display_name")?;
        check_len(&a.notes, 500, "notes")?;
        check_len(&a.role, 60, "role")?;
        check_len(&a.device, 60, "device")?;
        check_len(&a.last_used, 40, "last_used")?;
        if let Some(url) = &a.avatar_url {
            if !valid_avatar_url(url) {
                return Err("avatar_url fora do CDN oficial do Roblox".into());
            }
        }
        if seen.insert(a.username.to_lowercase()) {
            out.push(a);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------
// Persistência (escrita atômica + .bak)
// ------------------------------------------------------------------

fn accounts_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("sem pasta de dados: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("accounts.json"))
}

fn parse_accounts(raw: &str) -> Result<Vec<Account>, String> {
    let accounts: Vec<Account> =
        serde_json::from_str(raw).map_err(|e| format!("accounts.json inválido: {e}"))?;
    validate_accounts(accounts)
}

#[tauri::command]
fn load_accounts(app: tauri::AppHandle) -> Result<Vec<Account>, String> {
    let file = accounts_file(&app)?;
    if !file.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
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
    let raw = serde_json::to_string_pretty(&accounts).map_err(|e| e.to_string())?;

    // Escreve num temporário e renomeia: nunca deixa o arquivo
    // principal pela metade se o app fechar no meio da escrita.
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, &raw).map_err(|e| e.to_string())?;
    if file.exists() {
        let bak = file.with_extension("json.bak");
        let _ = std::fs::copy(&file, &bak);
    }
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------
// Avatar / dados públicos (APIs oficiais, hosts fixos no código)
// ------------------------------------------------------------------

#[tauri::command]
async fn resolve_account(username: String) -> Result<ResolvedAccount, String> {
    tauri::async_runtime::spawn_blocking(move || resolve_account_blocking(username))
        .await
        .map_err(|e| format!("tarefa interrompida: {e}"))?
}

fn resolve_account_blocking(username: String) -> Result<ResolvedAccount, String> {
    let username = username.trim().to_string();
    if !valid_username(&username) {
        return Err("username inválido (3-20 caracteres: letras, números ou _)".into());
    }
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
        .map_err(|e| format!("falha ao consultar o Roblox: {e}"))?
        .into_json()
        .map_err(|e| format!("resposta inesperada do Roblox: {e}"))?;
    let entry = resp
        .get("data")
        .and_then(|d| d.get(0))
        .ok_or_else(|| format!("conta \"{username}\" não encontrada no Roblox"))?;
    let user_id = entry
        .get("id")
        .and_then(|v| v.as_u64())
        .ok_or("resposta do Roblox sem user id")?;
    let resolved_name = entry
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&username)
        .to_string();
    let display_name = entry
        .get("displayName")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // 2) avatar headshot público (a skin da conta).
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

    Ok(ResolvedAccount {
        username: resolved_name,
        display_name,
        user_id,
        avatar_url,
    })
}

// ------------------------------------------------------------------
// Cliente oficial: monitorar, abrir, fechar
// ------------------------------------------------------------------

fn is_roblox_player(name: &str) -> bool {
    name.to_lowercase().contains("robloxplayer")
}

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

/// Fecha o cliente oficial (só processos cujo nome contém
/// "robloxplayer", conferido aqui no Rust). Retorna quantos fechou.
#[tauri::command]
async fn close_roblox() -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(close_roblox_blocking)
        .await
        .map_err(|e| format!("tarefa interrompida: {e}"))?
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
    let url = match place_id {
        Some(id) if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) => {
            format!("roblox://placeId={id}")
        }
        Some(_) => return Err("PlaceId precisa ser só números".into()),
        None => "https://www.roblox.com/home".to_string(),
    };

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

    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------
// Backup criptografado (Argon2id + XChaCha20-Poly1305)
// A senha é só do backup, escolhida pelo usuário e nunca salva.
// ------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct BackupFile {
    format: String,
    version: u32,
    kdf: String,
    salt: String,
    nonce: String,
    ciphertext: String,
}

fn derive_key(password: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    if password.chars().count() < 8 {
        return Err("a senha do backup precisa de pelo menos 8 caracteres".into());
    }
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| format!("falha ao derivar a chave: {e}"))?;
    Ok(key)
}

#[tauri::command]
async fn export_backup(password: String, accounts: Vec<Account>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || encrypt_backup(&password, accounts))
        .await
        .map_err(|e| format!("tarefa interrompida: {e}"))?
}

fn encrypt_backup(password: &str, accounts: Vec<Account>) -> Result<String, String> {
    let accounts = validate_accounts(accounts)?;
    let plaintext = serde_json::to_vec(&accounts).map_err(|e| e.to_string())?;

    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);

    let key = derive_key(password, &salt)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|e| format!("falha ao preparar a criptografia: {e}"))?;
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_ref())
        .map_err(|_| "falha ao criptografar o backup".to_string())?;

    let file = BackupFile {
        format: "roblox-account-manager-backup".into(),
        version: 1,
        kdf: "argon2id".into(),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce),
        ciphertext: B64.encode(ciphertext),
    };
    serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_backup(password: String, content: String) -> Result<Vec<Account>, String> {
    tauri::async_runtime::spawn_blocking(move || decrypt_backup(&password, &content))
        .await
        .map_err(|e| format!("tarefa interrompida: {e}"))?
}

fn decrypt_backup(password: &str, content: &str) -> Result<Vec<Account>, String> {
    if content.len() > MAX_BACKUP_BYTES {
        return Err("arquivo de backup grande demais".into());
    }
    let file: BackupFile =
        serde_json::from_str(content).map_err(|_| "arquivo de backup inválido".to_string())?;
    if file.format != "roblox-account-manager-backup" || file.version != 1 {
        return Err("formato de backup não reconhecido".into());
    }
    let salt = B64
        .decode(&file.salt)
        .map_err(|_| "backup corrompido (salt)".to_string())?;
    let nonce = B64
        .decode(&file.nonce)
        .map_err(|_| "backup corrompido (nonce)".to_string())?;
    let ciphertext = B64
        .decode(&file.ciphertext)
        .map_err(|_| "backup corrompido (conteúdo)".to_string())?;
    if salt.len() != 16 || nonce.len() != 24 {
        return Err("backup corrompido (tamanhos)".into());
    }

    let key = derive_key(password, &salt)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|e| format!("falha ao preparar a criptografia: {e}"))?;
    let plaintext = cipher
        .decrypt(XNonce::from_slice(&nonce), ciphertext.as_ref())
        .map_err(|_| "senha errada ou backup corrompido".to_string())?;
    let accounts: Vec<Account> = serde_json::from_slice(&plaintext)
        .map_err(|_| "conteúdo do backup inválido".to_string())?;
    validate_accounts(accounts)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn account(name: &str) -> Account {
        Account {
            username: name.into(),
            display_name: None,
            user_id: Some(123),
            group: "Principal".into(),
            favorite: false,
            last_used: None,
            notes: None,
            role: Some("Jogando · este PC".into()),
            device: None,
            avatar_url: Some("https://tr.rbxcdn.com/abc/150/150/Image/Png".into()),
        }
    }

    #[test]
    fn username_validation() {
        assert!(valid_username("conta_principal"));
        assert!(valid_username("abc123"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("_abc"));
        assert!(!valid_username("abc_"));
        assert!(!valid_username("nome com espaço"));
        assert!(!valid_username("nome<script>"));
        assert!(!valid_username(&"a".repeat(21)));
    }

    #[test]
    fn avatar_url_only_official_cdn() {
        assert!(valid_avatar_url("https://tr.rbxcdn.com/x.png"));
        assert!(valid_avatar_url("https://rbxcdn.com/x.png"));
        assert!(!valid_avatar_url("http://tr.rbxcdn.com/x.png"));
        assert!(!valid_avatar_url("https://evil.com/x.png"));
        assert!(!valid_avatar_url("https://rbxcdn.com.evil.com/x.png"));
        assert!(!valid_avatar_url("javascript:alert(1)"));
    }

    #[test]
    fn validate_dedupes_and_rejects_bad() {
        let out = validate_accounts(vec![account("Kaio"), account("kaio"), account("outra")])
            .unwrap();
        assert_eq!(out.len(), 2);
        let mut bad = account("ok_name");
        bad.avatar_url = Some("https://evil.com/x.png".into());
        assert!(validate_accounts(vec![bad]).is_err());
    }

    #[test]
    fn backup_roundtrip_and_wrong_password() {
        let accounts = vec![account("conta_um"), account("conta_dois")];
        let encrypted = encrypt_backup("senha-de-teste-123", accounts).unwrap();
        // O arquivo não vaza os usernames em texto puro.
        assert!(!encrypted.contains("conta_um"));
        let back = decrypt_backup("senha-de-teste-123", &encrypted).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].username, "conta_um");
        assert_eq!(back[0].avatar_url.as_deref(), Some("https://tr.rbxcdn.com/abc/150/150/Image/Png"));
        assert!(decrypt_backup("senha-errada-456", &encrypted).is_err());
        assert!(encrypt_backup("curta", vec![account("conta_um")]).is_err());
    }

    #[test]
    fn old_accounts_json_still_parses() {
        // Formato da v0.1.0, sem avatar_url/display_name.
        let raw = r#"[{"username":"conta_antiga","display_name":null,"user_id":42,
            "group":"Alt","favorite":true,"last_used":null,"notes":null,
            "role":"AFK · celular","device":null}]"#;
        let parsed = parse_accounts(raw).unwrap();
        assert_eq!(parsed[0].username, "conta_antiga");
        assert!(parsed[0].avatar_url.is_none());
    }
}
