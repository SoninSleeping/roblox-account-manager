// Lógica pura do manager, sem Tauri: validação, whitelist de URLs,
// backup criptografado e testes. Separada de propósito — dá pra
// rodar `cargo test`/clippy nela em qualquer máquina, e o frontend
// (zona não confiável) nunca toca nisto direto, só via comandos IPC
// validados em lib.rs. Regras: docs/SEGURANCA-BLUEPRINT.md.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Url;
use zeroize::Zeroizing;

const MAX_ACCOUNTS: usize = 500;
pub(crate) const MAX_BACKUP_BYTES: usize = 5 * 1024 * 1024;
pub(crate) const MAX_ACCOUNTS_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_PASSWORD_CHARS: usize = 1024;
pub(crate) const USER_AGENT: &str = "RobloxAccountManager/0.3.0 (organizador local de contas)";
// Argon2id dos backups novos (v2): 64 MiB, 3 iterações, 1 lane —
// acima do mínimo OWASP (19 MiB/2). Os parâmetros vão gravados no
// arquivo; backups v1 (default da crate) continuam abrindo.
const ARGON_M_COST: u32 = 64 * 1024;
const ARGON_T_COST: u32 = 3;
const ARGON_P_COST: u32 = 1;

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

#[derive(Serialize, Clone)]
pub struct ResolvedAccount {
    pub username: String,
    pub display_name: Option<String>,
    pub user_id: u64,
    pub avatar_url: Option<String>,
}

// ------------------------------------------------------------------
// Validação
// ------------------------------------------------------------------

pub(crate) fn valid_username(name: &str) -> bool {
    (3..=20).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with('_')
        && !name.ends_with('_')
}

/// Só https://*.rbxcdn.com, sem userinfo nem porta estranha.
/// Parser oficial (`url`), nada de split manual de host.
pub(crate) fn valid_avatar_url(raw: &str) -> bool {
    // Só forma canônica: backslash/controle seriam reinterpretados
    // pelo parser (\\ vira / em esquema especial) — rejeita antes.
    if raw.len() > 500
        || raw
            .chars()
            .any(|c| c == '\\' || c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if let Some(port) = url.port() {
        if port != 443 {
            return false;
        }
    }
    match url.host_str() {
        Some(host) => host == "rbxcdn.com" || host.ends_with(".rbxcdn.com"),
        None => false,
    }
}

/// Whitelist de qualquer URL aberta fora do app: só o protocolo do
/// cliente oficial (`roblox://`) e https://*.roblox.com. Qualquer
/// outro esquema/host (file:, javascript:, cmd:...) é bloqueado.
pub(crate) fn validate_open_url(raw: &str) -> Result<Url, String> {
    if raw
        .chars()
        .any(|c| c == '\\' || c.is_control() || c.is_whitespace())
    {
        return Err("URL inválida".into());
    }
    let url = Url::parse(raw).map_err(|_| "URL inválida".to_string())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URL com credenciais embutidas não é permitida".into());
    }
    match url.scheme() {
        "roblox" => Ok(url),
        "https" => match url.host_str() {
            Some(host) if host == "roblox.com" || host.ends_with(".roblox.com") => Ok(url),
            _ => Err("domínio fora da whitelist do Roblox".into()),
        },
        _ => Err("esquema de URL não permitido".into()),
    }
}

/// Arquivos locais que o comando "apagar todos os dados" pode
/// remover — e só eles. Nome exato, sem caminho: qualquer outra
/// coisa na pasta de dados fica intocada (LGPD: exclusão de dados).
pub(crate) const WIPE_FILE_NAMES: [&str; 3] =
    ["accounts.json", "accounts.json.bak", "accounts.json.tmp"];

pub(crate) fn is_wipe_file_name(name: &str) -> bool {
    WIPE_FILE_NAMES.contains(&name)
}

fn check_len(value: &Option<String>, max: usize, field: &str) -> Result<(), String> {
    if let Some(v) = value {
        if v.chars().count() > max {
            return Err(format!("campo {field} longo demais (máx. {max})"));
        }
        if v.chars().any(|c| c.is_control()) {
            return Err(format!("campo {field} com caracteres inválidos"));
        }
    }
    Ok(())
}

/// Valida limites e remove duplicadas por username (sem diferenciar
/// maiúsculas), mantendo a primeira ocorrência.
pub(crate) fn validate_accounts(accounts: Vec<Account>) -> Result<Vec<Account>, String> {
    if accounts.len() > MAX_ACCOUNTS {
        return Err(format!("máximo de {MAX_ACCOUNTS} contas"));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(accounts.len());
    for a in accounts {
        if !valid_username(&a.username) {
            return Err("username inválido na lista de contas".into());
        }
        if a.group.chars().any(|c| c.is_control()) {
            return Err("nome de grupo com caracteres inválidos".into());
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

pub(crate) fn parse_accounts(raw: &str) -> Result<Vec<Account>, String> {
    let accounts: Vec<Account> =
        serde_json::from_str(raw).map_err(|_| "arquivo de contas inválido".to_string())?;
    validate_accounts(accounts)
}

/// Nome exato do executável oficial — nada de "contém": um processo
/// qualquer chamado "robloxplayer-qualquer-coisa" não é o cliente e
/// nunca deve ser monitorado nem fechado pelo manager.
pub(crate) fn is_roblox_player(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "robloxplayerbeta.exe" | "robloxplayerbeta" | "robloxplayer.exe" | "robloxplayer"
    )
}

/// RAM/CPU dos processos do cliente oficial rodando neste PC.
/// É só leitura/monitoramento — não limita, não injeta, não altera

// ------------------------------------------------------------------
// Backup criptografado (Argon2id + XChaCha20-Poly1305)
// A senha é só do backup, escolhida pelo usuário e nunca salva.
// ------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct BackupFile {
    format: String,
    version: u32,
    kdf: String,
    /// Parâmetros do Argon2id gravados a partir da v2 do formato.
    /// Ausentes = backup v1, que usava o default da crate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    m_cost: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    t_cost: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    p_cost: Option<u32>,
    salt: String,
    nonce: String,
    ciphertext: String,
}

/// Senha e chave derivada vivem em buffers `Zeroizing`: os bytes são
/// apagados da RAM ao sair de escopo (blueprint, higiene de memória).
fn check_password(password: &str) -> Result<(), String> {
    let n = password.chars().count();
    if n < 8 {
        return Err("a senha do backup precisa de pelo menos 8 caracteres".into());
    }
    if n > MAX_PASSWORD_CHARS {
        return Err("a senha do backup é longa demais".into());
    }
    Ok(())
}

fn derive_key(
    password: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<Zeroizing<[u8; 32]>, String> {
    check_password(password)?;
    // Tetos anti-DoS: backup adulterado não pode pedir Argon2 gigante
    // e travar a máquina ao importar.
    if !(8 * 1024..=256 * 1024).contains(&m_cost)
        || !(1..=10).contains(&t_cost)
        || !(1..=4).contains(&p_cost)
    {
        return Err("backup corrompido (parâmetros de criptografia)".into());
    }
    let params = Params::new(m_cost, t_cost, p_cost, Some(32))
        .map_err(|_| "backup corrompido (parâmetros de criptografia)".to_string())?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| "falha ao derivar a chave do backup".to_string())?;
    Ok(key)
}

pub(crate) fn encrypt_backup(password: &str, accounts: Vec<Account>) -> Result<String, String> {
    let accounts = validate_accounts(accounts)?;
    let plaintext = Zeroizing::new(
        serde_json::to_vec(&accounts).map_err(|_| "não consegui preparar o backup".to_string())?,
    );

    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    getrandom::getrandom(&mut salt)
        .and_then(|()| getrandom::getrandom(&mut nonce))
        .map_err(|_| "falha ao gerar aleatoriedade segura".to_string())?;

    let key = derive_key(password, &salt, ARGON_M_COST, ARGON_T_COST, ARGON_P_COST)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref())
        .map_err(|_| "falha ao preparar a criptografia".to_string())?;
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_ref())
        .map_err(|_| "falha ao criptografar o backup".to_string())?;

    let file = BackupFile {
        format: "roblox-account-manager-backup".into(),
        version: 2,
        kdf: "argon2id".into(),
        m_cost: Some(ARGON_M_COST),
        t_cost: Some(ARGON_T_COST),
        p_cost: Some(ARGON_P_COST),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce),
        ciphertext: B64.encode(ciphertext),
    };
    serde_json::to_string_pretty(&file)
        .map_err(|_| "não consegui montar o arquivo de backup".to_string())
}

pub(crate) fn decrypt_backup(password: &str, content: &str) -> Result<Vec<Account>, String> {
    if content.len() > MAX_BACKUP_BYTES {
        return Err("arquivo de backup grande demais".into());
    }
    let file: BackupFile =
        serde_json::from_str(content).map_err(|_| "arquivo de backup inválido".to_string())?;
    if file.format != "roblox-account-manager-backup" || file.kdf != "argon2id" {
        return Err("formato de backup não reconhecido".into());
    }
    // v1: parâmetros default da crate na época (19 MiB/2/1).
    // v2: parâmetros gravados no arquivo, validados com tetos.
    let (m_cost, t_cost, p_cost) = match file.version {
        1 => (19 * 1024, 2, 1),
        2 => (
            file.m_cost.ok_or("backup corrompido (parâmetros)")?,
            file.t_cost.ok_or("backup corrompido (parâmetros)")?,
            file.p_cost.ok_or("backup corrompido (parâmetros)")?,
        ),
        _ => return Err("versão de backup não suportada".into()),
    };
    let salt = B64
        .decode(&file.salt)
        .map_err(|_| "backup corrompido (salt)".to_string())?;
    let nonce = B64
        .decode(&file.nonce)
        .map_err(|_| "backup corrompido (nonce)".to_string())?;
    let ciphertext = B64
        .decode(&file.ciphertext)
        .map_err(|_| "backup corrompido (conteúdo)".to_string())?;
    if salt.len() != 16 || nonce.len() != 24 || ciphertext.len() > MAX_BACKUP_BYTES {
        return Err("backup corrompido (tamanhos)".into());
    }

    let key = derive_key(password, &salt, m_cost, t_cost, p_cost)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref())
        .map_err(|_| "falha ao preparar a criptografia".to_string())?;
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(XNonce::from_slice(&nonce), ciphertext.as_ref())
            .map_err(|_| "senha errada ou backup corrompido".to_string())?,
    );
    if plaintext.len() > MAX_BACKUP_BYTES {
        return Err("conteúdo do backup grande demais".into());
    }
    let accounts: Vec<Account> = serde_json::from_slice(&plaintext)
        .map_err(|_| "conteúdo do backup inválido".to_string())?;
    validate_accounts(accounts)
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
        let out =
            validate_accounts(vec![account("Kaio"), account("kaio"), account("outra")]).unwrap();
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
        assert_eq!(
            back[0].avatar_url.as_deref(),
            Some("https://tr.rbxcdn.com/abc/150/150/Image/Png")
        );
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

    #[test]
    fn avatar_url_rejects_tricks() {
        assert!(!valid_avatar_url("https://tr.rbxcdn.com@evil.com/x.png"));
        assert!(!valid_avatar_url("https://tr.rbxcdn.com:8443/x.png"));
        assert!(!valid_avatar_url("https://user:pass@tr.rbxcdn.com/x.png"));
        assert!(!valid_avatar_url("https://tr.rbxcdn.com\\@evil.com/x.png"));
        assert!(valid_avatar_url("https://tr.rbxcdn.com:443/x.png"));
    }

    #[test]
    fn open_url_whitelist() {
        assert!(validate_open_url("roblox://placeId=123").is_ok());
        assert!(validate_open_url("https://www.roblox.com/home").is_ok());
        assert!(validate_open_url("https://roblox.com/home").is_ok());
        assert!(validate_open_url("https://www.roblox.com.evil.com/").is_err());
        assert!(validate_open_url("http://www.roblox.com/home").is_err());
        assert!(validate_open_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(validate_open_url("javascript:alert(1)").is_err());
        assert!(validate_open_url("cmd://calc").is_err());
        assert!(validate_open_url("https://user@www.roblox.com/").is_err());
    }

    #[test]
    fn process_name_is_exact() {
        assert!(is_roblox_player("RobloxPlayerBeta.exe"));
        assert!(is_roblox_player("robloxplayerbeta"));
        assert!(!is_roblox_player("RobloxPlayerBetaEvil.exe"));
        assert!(!is_roblox_player("meu-robloxplayer.exe"));
        assert!(!is_roblox_player("RobloxStudioBeta.exe"));
    }

    #[test]
    fn limits_anti_dos() {
        let many: Vec<Account> = (0..=MAX_ACCOUNTS)
            .map(|i| account(&format!("conta_{i}")))
            .collect();
        assert!(validate_accounts(many).is_err());
        assert!(check_password(&"a".repeat(MAX_PASSWORD_CHARS + 1)).is_err());
        assert!(decrypt_backup("senha-de-teste-123", &"x".repeat(MAX_BACKUP_BYTES + 1)).is_err());
        // Parâmetros Argon2 absurdos num backup adulterado são barrados.
        assert!(derive_key("senha-de-teste-123", &[0u8; 16], u32::MAX, 3, 1).is_err());
        assert!(derive_key("senha-de-teste-123", &[0u8; 16], ARGON_M_COST, 999, 1).is_err());
    }

    #[test]
    fn backup_v1_still_opens() {
        // Monta um backup no formato v1 (params default da crate,
        // sem campos m/t/p) e confirma que continua importando.
        let accounts = vec![account("conta_legado")];
        let plaintext = serde_json::to_vec(&accounts).unwrap();
        let salt = [7u8; 16];
        let nonce = [9u8; 24];
        let key = derive_key("senha-de-teste-123", &salt, 19 * 1024, 2, 1).unwrap();
        let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref()).unwrap();
        let ciphertext = cipher
            .encrypt(XNonce::from_slice(&nonce), plaintext.as_ref())
            .unwrap();
        let file = serde_json::json!({
            "format": "roblox-account-manager-backup",
            "version": 1,
            "kdf": "argon2id",
            "salt": B64.encode(salt),
            "nonce": B64.encode(nonce),
            "ciphertext": B64.encode(ciphertext),
        });
        let back = decrypt_backup("senha-de-teste-123", &file.to_string()).unwrap();
        assert_eq!(back[0].username, "conta_legado");
        // E o formato novo grava versão 2 com parâmetros.
        let v2 = encrypt_backup("senha-de-teste-123", vec![account("conta_nova")]).unwrap();
        assert!(v2.contains("\"version\": 2"));
        assert!(v2.contains("\"m_cost\""));
    }

    #[test]
    fn wipe_only_touches_own_files() {
        assert!(is_wipe_file_name("accounts.json"));
        assert!(is_wipe_file_name("accounts.json.bak"));
        assert!(is_wipe_file_name("accounts.json.tmp"));
        assert!(!is_wipe_file_name("accounts.json.bak2"));
        assert!(!is_wipe_file_name("../accounts.json"));
        assert!(!is_wipe_file_name("outro.json"));
        assert!(!is_wipe_file_name(""));
    }
}
