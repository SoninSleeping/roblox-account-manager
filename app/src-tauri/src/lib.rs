// Backend Rust do gerenciador.
//
// Escopo: organizar contas localmente (só dados públicos), mostrar
// RAM/CPU do cliente oficial rodando neste PC e abrir o Roblox
// oficial. Sem senha do Roblox, sem cookie de sessão, sem
// multi-instância — login é sempre na janela oficial.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use sysinfo::{ProcessesToUpdate, System};
use tauri::Manager;

#[derive(Serialize, Deserialize, Clone)]
pub struct Account {
    pub username: String,
    pub display_name: Option<String>,
    pub user_id: Option<u64>,
    pub group: String,
    pub favorite: bool,
    pub last_used: Option<String>,
    pub notes: Option<String>,
    /// Papel da conta no esquema do usuário (ex.: "Jogando · este PC",
    /// "AFK · celular"). Só organização local.
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub device: Option<String>,
}

#[derive(Serialize)]
pub struct ProcessStats {
    pub pid: u32,
    pub name: String,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
}

fn accounts_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("sem pasta de dados: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("accounts.json"))
}

#[tauri::command]
fn load_accounts(app: tauri::AppHandle) -> Result<Vec<Account>, String> {
    let file = accounts_file(&app)?;
    if !file.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    serde_json::from_str(&raw).map_err(|e| format!("accounts.json inválido: {e}"))
}

#[tauri::command]
fn save_accounts(app: tauri::AppHandle, accounts: Vec<Account>) -> Result<(), String> {
    let file = accounts_file(&app)?;
    let raw = serde_json::to_string_pretty(&accounts).map_err(|e| e.to_string())?;
    std::fs::write(&file, raw).map_err(|e| e.to_string())
}

/// RAM/CPU dos processos do cliente oficial rodando neste PC.
/// É só leitura/monitoramento — não limita, não injeta, não altera
/// o processo.
#[tauri::command]
fn roblox_process_stats() -> Vec<ProcessStats> {
    let mut system = System::new_all();
    // CPU% é calculado pela diferença entre duas leituras; sem a
    // segunda leitura o número vem zerado/errado.
    system.refresh_processes(ProcessesToUpdate::All, true);
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_processes(ProcessesToUpdate::All, true);

    system
        .processes()
        .values()
        .filter(|p| {
            p.name()
                .to_string_lossy()
                .to_lowercase()
                .contains("robloxplayer")
        })
        .map(|p| ProcessStats {
            pid: p.pid().as_u32(),
            name: p.name().to_string_lossy().into_owned(),
            memory_bytes: p.memory(),
            cpu_percent: p.cpu_usage(),
        })
        .collect()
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            load_accounts,
            save_accounts,
            roblox_process_stats,
            open_roblox
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Tauri");
}
