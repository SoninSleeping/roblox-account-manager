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
pub(crate) const USER_AGENT: &str = "RobloxAccountManager/0.6.2 (organizador local de contas)";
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
    /// Nome personalizado local mostrado no card em vez do
    /// display name. Só organização — não muda nada no Roblox.
    #[serde(default)]
    pub alias: Option<String>,
    /// Quando a conta entrou no organizador (ISO, registro local).
    #[serde(default)]
    pub added_at: Option<String>,
    /// Papel da conta no esquema do usuário (ex.: "Jogando · este PC",
    /// "AFK · celular"). Só organização local.
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub device: Option<String>,
    /// URL pública do avatar (skin) no CDN do Roblox (rbxcdn.com).
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// Marcação manual do usuário: "já loguei neste perfil".
    /// Só um lembrete local — o app não lê a sessão do navegador
    /// nem promete que ela continua válida.
    #[serde(default)]
    pub profile_ready: bool,
    /// Último jogo aberto a partir do perfil desta conta.
    #[serde(default)]
    pub last_place_id: Option<u64>,
    /// Saúde pública da conta (API oficial, sem login): banida/
    /// desativada, data de criação e contagens públicas. Só dado
    /// público do perfil — nada de sessão/cookie.
    #[serde(default)]
    pub banned: bool,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub friends_count: Option<u64>,
    #[serde(default)]
    pub followers_count: Option<u64>,
    /// Histórico local de jogos abertos pelo perfil desta conta
    /// NESTE app (contagem + último acesso por PlaceId). É registro
    /// do uso do próprio usuário no manager — não é presença nem
    /// rastreamento; o app não sabe o que ele joga fora daqui.
    #[serde(default)]
    pub play_history: Vec<PlayHistoryEntry>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct PlayHistoryEntry {
    pub place_id: u64,
    pub name: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    pub count: u32,
    #[serde(default)]
    pub last_played: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct ResolvedAccount {
    pub username: String,
    pub display_name: Option<String>,
    pub user_id: u64,
    pub avatar_url: Option<String>,
    pub banned: bool,
    pub created: Option<String>,
    pub friends_count: Option<u64>,
    pub followers_count: Option<u64>,
}

/// Data de criação vinda da API: ISO curto, sem controle. Qualquer
/// outra coisa é descartada (input não confiável).
pub(crate) fn sanitize_created(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > 40 || raw.chars().any(|c| c.is_control()) {
        return None;
    }
    // Só o prefixo de data AAAA-MM-DD interessa pra UI.
    let date = raw.get(..10)?;
    let ok = date.chars().enumerate().all(|(i, c)| {
        if i == 4 || i == 7 {
            c == '-'
        } else {
            c.is_ascii_digit()
        }
    });
    if ok {
        Some(date.to_string())
    } else {
        None
    }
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

/// Páginas oficiais fixas que o frontend pode pedir pelo nome.
/// O frontend nunca manda URL: só "login" ou "home", e a URL é
/// constante aqui — sem senha, sem cookie, sem login automático.
pub(crate) fn official_page_url(page: &str) -> Result<&'static str, String> {
    match page {
        "login" => Ok("https://www.roblox.com/login"),
        "home" => Ok("https://www.roblox.com/home"),
        _ => Err("página oficial desconhecida".into()),
    }
}

/// Nome do perfil de navegador da conta, derivado do username:
/// só [a-z0-9_-], com prefixo fixo. O perfil guarda a sessão no
/// próprio navegador — o app nunca lê cookie/senha/sessão dele,
/// só abre o navegador apontando pra esse perfil.
pub(crate) fn browser_profile_dir(username: &str) -> Result<String, String> {
    if !valid_username(username) {
        return Err("username inválido".into());
    }
    let clean: String = username
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() || clean.len() > 20 {
        return Err("username inválido".into());
    }
    Ok(format!("roblox-{clean}"))
}

/// Destino dentro do perfil da conta. O frontend só manda o nome
/// ("home"/"login"/"game") e, no jogo, o PlaceId — a URL é sempre
/// remontada aqui a partir de constantes + u64 validado. É assim
/// que o Jogar abre o Player na conta certa: a página oficial do
/// jogo abre no perfil autenticado daquela conta e o Play de lá
/// usa a sessão daquele perfil. O protocolo roblox:// sozinho não
/// identifica conta nenhuma — ele usa a sessão atual do Player.
pub(crate) fn browser_destination(dest: &str, place_id: Option<u64>) -> Result<String, String> {
    match dest.trim() {
        "home" => Ok("https://www.roblox.com/home".into()),
        "login" => Ok("https://www.roblox.com/login".into()),
        // Páginas oficiais da conta, abertas DENTRO do perfil dela:
        // ele vê avisos/punições/ban logado na página oficial; o
        // app não lê nem guarda nada disso (sem sessão/cookie,
        // sem API autenticada de moderação).
        "status" => Ok("https://www.roblox.com/report-appeals".into()),
        "settings" => Ok("https://www.roblox.com/my/account".into()),
        "security" => Ok("https://www.roblox.com/my/account#!/security".into()),
        "game" => match place_id {
            Some(id) if id > 0 => Ok(format!("https://www.roblox.com/games/{id}")),
            _ => Err("jogo inválido pra abrir no perfil".into()),
        },
        _ => Err("destino desconhecido no perfil da conta".into()),
    }
}

/// Navegador dos perfis: escolha lembrada nas settings.
/// "auto" = primeiro encontrado (Edge, depois Chrome).
pub(crate) fn validate_browser_choice(raw: &str) -> Result<String, String> {
    match raw.trim().to_lowercase().as_str() {
        "auto" | "edge" | "chrome" => Ok(raw.trim().to_lowercase()),
        _ => Err("navegador inválido (auto, edge ou chrome)".into()),
    }
}

/// Componentes do caminho do perfil da conta dentro da pasta de
/// dados do app: account-browser-profiles/<navegador>/<perfil>.
/// Cada conta abre o Edge/Chrome com --user-data-dir próprio ali
/// (ideia aproveitada da versão paralela do Kaio, v0.5.0-dev):
/// isolamento total entre contas, sem poluir os perfis do
/// navegador pessoal, e o "apagar todos os dados" consegue
/// remover os perfis junto. O app nunca lê o conteúdo dessa
/// pasta, muito menos cookie/sessão — só confere se o marcador
/// de perfil lançado existe.
pub(crate) fn account_profile_rel_path(
    browser: &str,
    username: &str,
) -> Result<Vec<String>, String> {
    let profile = browser_profile_dir(username)?;
    let kind = match browser {
        "edge" | "chrome" => browser,
        _ => return Err("navegador inválido (edge ou chrome)".into()),
    };
    Ok(vec![
        "account-browser-profiles".to_string(),
        kind.to_string(),
        profile,
    ])
}

/// Arquivos locais que o comando "apagar todos os dados" pode
/// remover — e só eles. Nome exato, sem caminho: qualquer outra
/// coisa na pasta de dados fica intocada (LGPD: exclusão de dados).
pub(crate) const WIPE_FILE_NAMES: [&str; 6] = [
    "accounts.json",
    "accounts.json.bak",
    "accounts.json.tmp",
    "app-state.json",
    "app-state.json.bak",
    "app-state.json.tmp",
];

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
        if a.group.trim().is_empty() {
            return Err("conta sem grupo".into());
        }
        if a.group.chars().any(|c| c.is_control()) {
            return Err("nome de grupo com caracteres inválidos".into());
        }
        check_len(&a.created, 40, "created")?;
        if a.play_history.len() > 50 {
            return Err("histórico local de jogos grande demais".into());
        }
        for h in &a.play_history {
            if h.place_id == 0 || h.count == 0 || h.count > 100_000 {
                return Err("histórico local de jogos inválido".into());
            }
            if h.name.chars().count() > 120 || h.name.chars().any(|c| c.is_control()) {
                return Err("nome de jogo do histórico inválido".into());
            }
            check_len(&h.last_played, 40, "last_played")?;
            if let Some(icon) = &h.icon_url {
                if !valid_avatar_url(icon) {
                    return Err("ícone do histórico fora do CDN oficial".into());
                }
            }
        }
        if a.group.chars().count() > 40 {
            return Err("nome de grupo longo demais (máx. 40)".into());
        }
        check_len(&a.display_name, 60, "display_name")?;
        check_len(&a.notes, 500, "notes")?;
        check_len(&a.alias, 40, "alias")?;
        check_len(&a.added_at, 40, "added_at")?;
        check_len(&a.role, 60, "role")?;
        check_len(&a.device, 60, "device")?;
        check_len(&a.last_used, 40, "last_used")?;
        if a.last_place_id == Some(0) {
            return Err("último jogo da conta inválido".into());
        }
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
// Settings, grupos e jogos (app-state.json)
// ------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_true")]
    pub show_stats: bool,
    #[serde(default = "default_poll_secs")]
    pub poll_secs: u32,
    #[serde(default = "default_ram_alert_gb")]
    pub ram_alert_gb: f32,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    /// Navegador dos perfis por conta: "auto" | "edge" | "chrome".
    #[serde(default = "default_browser")]
    pub browser: String,
    /// Visão compacta/densa dos cards de conta.
    #[serde(default)]
    pub compact: bool,
    /// Geometria da janela lembrada entre aberturas (pixels
    /// físicos). None = ainda não salvo; usa o padrão do
    /// tauri.conf.json. Validada em validate_settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_y: Option<i32>,
    #[serde(default)]
    pub window_maximized: bool,
}
fn default_accent() -> String {
    "#e8d5ae".into()
}
fn default_true() -> bool {
    true
}
fn default_poll_secs() -> u32 {
    2
}
fn default_ram_alert_gb() -> f32 {
    3.0
}
fn default_browser() -> String {
    "auto".into()
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: default_accent(),
            show_stats: true,
            poll_secs: 2,
            ram_alert_gb: 3.0,
            close_to_tray: true,
            browser: default_browser(),
            compact: false,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            window_maximized: false,
        }
    }
}
pub(crate) fn validate_settings(mut s: Settings) -> Result<Settings, String> {
    // Cor só em #rrggbb: nada de CSS arbitrário vindo do frontend.
    let hex = s.accent.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("cor de destaque inválida".into());
    }
    s.accent = format!("#{}", hex.to_lowercase());
    if !(1..=30).contains(&s.poll_secs) {
        return Err("intervalo de monitoramento inválido (1-30s)".into());
    }
    if !s.ram_alert_gb.is_finite() || !(0.5..=16.0).contains(&s.ram_alert_gb) {
        return Err("limite de alerta de RAM inválido".into());
    }
    s.browser = validate_browser_choice(&s.browser)?;
    // Geometria lembrada: faixas sãs (mínimos do tauri.conf.json
    // pra cima, teto generoso pra monitores grandes/ultrawide).
    // Fora da faixa = descarta o valor, não quebra o boot.
    if s.window_width.is_some_and(|w| !(900..=7680).contains(&w)) {
        s.window_width = None;
    }
    if s.window_height.is_some_and(|h| !(600..=4320).contains(&h)) {
        s.window_height = None;
    }
    if s.window_x.is_some_and(|x| !(-7680..=7680).contains(&x)) {
        s.window_x = None;
    }
    if s.window_y.is_some_and(|y| !(-4320..=4320).contains(&y)) {
        s.window_y = None;
    }
    Ok(s)
}

pub(crate) fn validate_group_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(|c| c.is_control()) {
        return Err("nome de grupo inválido (1-40 caracteres)".into());
    }
    Ok(name.to_string())
}
pub(crate) fn validate_groups(groups: Vec<String>) -> Result<Vec<String>, String> {
    if groups.len() > 50 {
        return Err("máximo de 50 grupos".into());
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for g in groups {
        let g = validate_group_name(&g)?;
        if seen.insert(g.to_lowercase()) {
            out.push(g);
        }
    }
    if out.is_empty() {
        out.push("Principal".into());
    }
    Ok(out)
}

#[derive(Serialize, Deserialize, Clone)]
pub struct GameEntry {
    pub place_id: u64,
    #[serde(default)]
    pub universe_id: Option<u64>,
    pub name: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_played: Option<String>,
    #[serde(default)]
    pub playing: Option<u64>,
}
#[derive(Serialize, Clone)]
pub struct GamePlaying {
    pub universe_id: u64,
    pub place_id: u64,
    pub playing: u64,
}
#[derive(Serialize, Clone)]
pub struct ServerEntry {
    pub id: String,
    pub playing: u32,
    pub max_players: u32,
    pub ping: u32,
}
pub(crate) fn sanitize_api_text(raw: &str, max: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}
pub(crate) fn validate_games(games: Vec<GameEntry>) -> Result<Vec<GameEntry>, String> {
    if games.len() > 100 {
        return Err("máximo de 100 jogos salvos".into());
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for mut g in games {
        if g.place_id == 0 {
            return Err("PlaceId inválido".into());
        }
        g.name = sanitize_api_text(&g.name, 120);
        if g.name.is_empty() {
            return Err("jogo sem nome".into());
        }
        if let Some(icon) = &g.icon_url {
            if !valid_avatar_url(icon) {
                return Err("ícone de jogo fora do CDN oficial".into());
            }
        }
        check_len(&g.last_played, 40, "last_played")?;
        if seen.insert(g.place_id) {
            out.push(g);
        }
    }
    Ok(out)
}

/// Filtra e ordena servidores públicos (lógica pura, testável):
/// ping máximo, faixa de jogadores e ordenação por jogadores
/// (mais vazio primeiro) ou por ping (menor primeiro).
pub(crate) fn filter_servers(
    mut servers: Vec<ServerEntry>,
    max_ping: Option<u32>,
    min_players: Option<u32>,
    max_players: Option<u32>,
    sort_by_ping: bool,
) -> Vec<ServerEntry> {
    servers.retain(|s| {
        max_ping.is_none_or(|m| s.ping <= m)
            && min_players.is_none_or(|m| s.playing >= m)
            && max_players.is_none_or(|m| s.playing <= m)
    });
    if sort_by_ping {
        servers.sort_by_key(|s| (s.ping, s.playing));
    } else {
        servers.sort_by_key(|s| (s.playing, s.ping));
    }
    servers
}

/// Jogos "em alta" da explore-api pública (get-sorts): pega a
/// lista "top-trending" (ou a primeira com jogos, se o nome
/// mudar), deduplica por PlaceId e limita a 24. Lógica pura:
/// recebe o JSON já baixado em lib.rs (host fixo, cooldown, 429).
/// Só IDs numéricos e texto sanitizado sobrevivem.
pub(crate) fn parse_trending_games(v: &serde_json::Value) -> Vec<GameEntry> {
    let sorts = match v.get("sorts").and_then(|x| x.as_array()) {
        Some(s) => s,
        None => return Vec::new(),
    };
    let pick = sorts
        .iter()
        .find(|s| s.get("sortId").and_then(|x| x.as_str()) == Some("top-trending"))
        .or_else(|| {
            sorts.iter().find(|s| {
                s.get("games")
                    .and_then(|g| g.as_array())
                    .is_some_and(|g| !g.is_empty())
            })
        });
    let mut out: Vec<GameEntry> = Vec::new();
    let mut seen = HashSet::new();
    if let Some(games) = pick.and_then(|s| s.get("games")).and_then(|g| g.as_array()) {
        for g in games {
            if out.len() >= 24 {
                break;
            }
            let (Some(place), Some(universe)) = (
                g.get("rootPlaceId").and_then(|x| x.as_u64()),
                g.get("universeId").and_then(|x| x.as_u64()),
            ) else {
                continue;
            };
            if place == 0 || universe == 0 || !seen.insert(place) {
                continue;
            }
            let name = sanitize_api_text(
                g.get("name").and_then(|x| x.as_str()).unwrap_or("Jogo"),
                120,
            );
            if name.is_empty() {
                continue;
            }
            out.push(GameEntry {
                place_id: place,
                universe_id: Some(universe),
                name,
                icon_url: None,
                favorite: false,
                last_played: None,
                playing: g.get("playerCount").and_then(|x| x.as_u64()),
            });
        }
    }
    out
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct AppState {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub games: Vec<GameEntry>,
    /// Última conta aberta/jogada a partir do perfil dela.
    #[serde(default)]
    pub last_account: Option<String>,
}
pub(crate) fn validate_state(mut state: AppState) -> Result<AppState, String> {
    state.settings = validate_settings(state.settings)?;
    state.groups = validate_groups(state.groups)?;
    state.games = validate_games(state.games)?;
    if let Some(name) = &state.last_account {
        if !valid_username(name) {
            return Err("última conta inválida".into());
        }
    }
    Ok(state)
}
pub(crate) fn parse_state(raw: &str) -> Result<AppState, String> {
    let state: AppState =
        serde_json::from_str(raw).map_err(|_| "arquivo de preferências inválido".to_string())?;
    validate_state(state)
}

/// PlaceId estritamente numérico com teto (u64, sem sinal/espaço).
pub(crate) fn parse_place_id(raw: &str) -> Result<u64, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 20 || !raw.chars().all(|c| c.is_ascii_digit()) {
        return Err("PlaceId precisa ser só números".into());
    }
    let id: u64 = raw.parse().map_err(|_| "PlaceId inválido".to_string())?;
    if id == 0 {
        return Err("PlaceId inválido".into());
    }
    Ok(id)
}
/// gameInstanceId é UUID: hex e hífens, tamanho exato.
pub(crate) fn valid_game_instance_id(raw: &str) -> bool {
    raw.len() == 36
        && raw.chars().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
pub(crate) fn valid_link_code(raw: &str) -> bool {
    (8..=128).contains(&raw.len())
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
/// Link VIP colado pelo usuário: só https://*.roblox.com/games/<id>
/// com privateServerLinkCode, ou roblox://placeId=<id>&linkCode=...
/// Devolve (place_id, link_code) já validados — a URL final é
/// remontada no Rust, nunca repassa o texto colado.
pub(crate) fn parse_vip_link(raw: &str) -> Result<(u64, String), String> {
    let raw = raw.trim();
    // roblox://placeId=..&linkCode=.. não é URL hierárquica comum
    // pro parser (o "host" viraria placeId=..): trata a query na mão,
    // com os mesmos validadores estritos.
    if let Some(rest) = raw.strip_prefix("roblox://") {
        let mut place = None;
        let mut code = None;
        for pair in rest.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "placeId" => place = parse_place_id(v).ok(),
                    "linkCode" | "privateServerLinkCode" => {
                        if valid_link_code(v) {
                            code = Some(v.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        return match (place, code) {
            (Some(p), Some(c)) => Ok((p, c)),
            _ => Err("link VIP inválido: cola o link oficial do servidor privado".into()),
        };
    }
    let url = validate_open_url(raw)?;
    let mut place: Option<u64> = None;
    let mut code: Option<String> = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "placeId" => place = parse_place_id(&v).ok(),
            "privateServerLinkCode" | "linkCode" => {
                if valid_link_code(&v) {
                    code = Some(v.into_owned());
                }
            }
            _ => {}
        }
    }
    if place.is_none() && url.scheme() == "https" {
        // /games/<placeId>/Nome-Do-Jogo
        let mut seg = url.path_segments().ok_or("link VIP inválido")?;
        if seg.next() == Some("games") {
            if let Some(id) = seg.next() {
                place = parse_place_id(id).ok();
            }
        }
    }
    match (place, code) {
        (Some(p), Some(c)) => Ok((p, c)),
        _ => Err("link VIP inválido: cola o link oficial do servidor privado".into()),
    }
}
/// Busca de jogo: texto curto, sem controle. Vai percent-encoded
/// pelo parser de URL, nunca concatenado cru.
pub(crate) fn validate_search_query(raw: &str) -> Result<String, String> {
    let q = raw.trim();
    if q.is_empty() || q.chars().count() > 60 || q.chars().any(|c| c.is_control()) {
        return Err("busca inválida (1-60 caracteres)".into());
    }
    Ok(q.to_string())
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

/// Conteúdo do backup completo (formato v3): contas + estado do
/// app (settings, grupos, jogos favoritos/recentes, navegador,
/// última conta). NUNCA inclui perfis de navegador nem sessões —
/// isso fica no navegador e não sai da máquina pelo backup.
/// Backups antigos (só contas) importam com `state: None`.
#[derive(Serialize, Deserialize, Clone)]
pub struct BackupContents {
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub state: Option<AppState>,
}

pub(crate) fn encrypt_backup(
    password: &str,
    accounts: Vec<Account>,
    state: Option<AppState>,
) -> Result<String, String> {
    let accounts = validate_accounts(accounts)?;
    let state = match state {
        Some(st) => Some(validate_state(st)?),
        None => None,
    };
    let contents = BackupContents { accounts, state };
    let plaintext = Zeroizing::new(
        serde_json::to_vec(&contents).map_err(|_| "não consegui preparar o backup".to_string())?,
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
        version: 3,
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

pub(crate) fn decrypt_backup(password: &str, content: &str) -> Result<BackupContents, String> {
    if content.len() > MAX_BACKUP_BYTES {
        return Err("arquivo de backup grande demais".into());
    }
    let file: BackupFile =
        serde_json::from_str(content).map_err(|_| "arquivo de backup inválido".to_string())?;
    if file.format != "roblox-account-manager-backup" || file.kdf != "argon2id" {
        return Err("formato de backup não reconhecido".into());
    }
    // v1: parâmetros default da crate na época (19 MiB/2/1).
    // v2/v3: parâmetros gravados no arquivo, validados com tetos.
    // v3 muda só o conteúdo: contas + estado (antes, só contas).
    let (m_cost, t_cost, p_cost) = match file.version {
        1 => (19 * 1024, 2, 1),
        2 | 3 => (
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
    // v3: objeto {accounts, state}. v1/v2: lista só de contas.
    if let Ok(contents) = serde_json::from_slice::<BackupContents>(&plaintext) {
        let accounts = validate_accounts(contents.accounts)?;
        let state = match contents.state {
            Some(st) => Some(validate_state(st)?),
            None => None,
        };
        return Ok(BackupContents { accounts, state });
    }
    let accounts: Vec<Account> = serde_json::from_slice(&plaintext)
        .map_err(|_| "conteúdo do backup inválido".to_string())?;
    Ok(BackupContents {
        accounts: validate_accounts(accounts)?,
        state: None,
    })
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
            alias: None,
            added_at: None,
            role: Some("Jogando · este PC".into()),
            device: None,
            avatar_url: Some("https://tr.rbxcdn.com/abc/150/150/Image/Png".into()),
            profile_ready: false,
            last_place_id: None,
            banned: false,
            created: None,
            friends_count: None,
            followers_count: None,
            play_history: Vec::new(),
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
        let encrypted = encrypt_backup("senha-de-teste-123", accounts, None).unwrap();
        // O arquivo não vaza os usernames em texto puro.
        assert!(!encrypted.contains("conta_um"));
        let back = decrypt_backup("senha-de-teste-123", &encrypted).unwrap();
        assert_eq!(back.accounts.len(), 2);
        assert_eq!(back.accounts[0].username, "conta_um");
        assert!(back.state.is_none());
        assert_eq!(
            back.accounts[0].avatar_url.as_deref(),
            Some("https://tr.rbxcdn.com/abc/150/150/Image/Png")
        );
        assert!(decrypt_backup("senha-errada-456", &encrypted).is_err());
        assert!(encrypt_backup("curta", vec![account("conta_um")], None).is_err());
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
    fn official_pages_are_fixed() {
        assert_eq!(
            official_page_url("login").unwrap(),
            "https://www.roblox.com/login"
        );
        assert_eq!(
            official_page_url("home").unwrap(),
            "https://www.roblox.com/home"
        );
        assert!(official_page_url("https://evil.com").is_err());
        assert!(official_page_url("../login").is_err());
        assert!(validate_open_url(official_page_url("login").unwrap()).is_ok());
    }

    #[test]
    fn browser_profile_dir_sanitized() {
        assert_eq!(
            browser_profile_dir("Conta_Teste1").unwrap(),
            "roblox-conta_teste1"
        );
        assert!(browser_profile_dir("../evil").is_err());
        assert!(browser_profile_dir("a b").is_err());
        assert!(browser_profile_dir("ab").is_err());
        assert!(browser_profile_dir("nome;rm").is_err());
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
        assert_eq!(back.accounts[0].username, "conta_legado");
        assert!(back.state.is_none());
        // E o formato novo grava versão 3 com parâmetros.
        let v3 = encrypt_backup("senha-de-teste-123", vec![account("conta_nova")], None).unwrap();
        assert!(v3.contains("\"version\": 3"));
        assert!(v3.contains("\"m_cost\""));
    }

    #[test]
    fn settings_groups_games_validation() {
        let mut st = AppState::default();
        st.settings.accent = "red; } body{display:none".into();
        assert!(validate_state(st).is_err());
        let mut st = AppState::default();
        st.settings.poll_secs = 999;
        assert!(validate_state(st).is_err());
        let st = validate_state(AppState {
            groups: vec!["Principal".into(), "principal".into(), " Alt ".into()],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(st.groups, vec!["Principal", "Alt"]);
        let game = GameEntry {
            place_id: 1818,
            universe_id: Some(13058),
            name: "Crossroads".into(),
            icon_url: Some("https://tr.rbxcdn.com/i.png".into()),
            favorite: true,
            last_played: None,
            playing: Some(10),
        };
        assert_eq!(validate_games(vec![game.clone(), game]).unwrap().len(), 1);
        let bad = validate_games(vec![GameEntry {
            place_id: 1,
            universe_id: None,
            name: "x".into(),
            icon_url: Some("https://evil.com/i.png".into()),
            favorite: false,
            last_played: None,
            playing: None,
        }]);
        assert!(bad.is_err());
        assert!(parse_state("{}").is_ok());
    }

    #[test]
    fn vip_link_and_ids() {
        assert_eq!(parse_place_id("1818").unwrap(), 1818);
        assert!(parse_place_id("18a8").is_err());
        assert!(parse_place_id("0").is_err());
        assert!(valid_game_instance_id(
            "ed895492-3e4c-494c-b736-3cca6f2d24f0"
        ));
        assert!(!valid_game_instance_id(
            "ed895492-3e4c-494c-b736-3cca6f2d24f0&x=1"
        ));
        let (p, c) = parse_vip_link(
            "https://www.roblox.com/games/1818/Crossroads?privateServerLinkCode=abcDEF123_-xyz",
        )
        .unwrap();
        assert_eq!(p, 1818);
        assert_eq!(c, "abcDEF123_-xyz");
        assert!(
            parse_vip_link("https://evil.com/games/1818/x?privateServerLinkCode=abcDEF123")
                .is_err()
        );
        assert!(parse_vip_link("https://www.roblox.com/games/1818/Crossroads").is_err());
        assert!(parse_vip_link("roblox://placeId=1818&linkCode=abcDEF123_-xyz").is_ok());
    }

    #[test]
    fn browser_destination_and_profile_path() {
        assert_eq!(
            browser_destination("home", None).unwrap(),
            "https://www.roblox.com/home"
        );
        assert_eq!(
            browser_destination("login", None).unwrap(),
            "https://www.roblox.com/login"
        );
        assert_eq!(
            browser_destination("game", Some(1818)).unwrap(),
            "https://www.roblox.com/games/1818"
        );
        // Jogo sem PlaceId válido não abre; destino livre não existe.
        assert!(browser_destination("game", None).is_err());
        assert!(browser_destination("game", Some(0)).is_err());
        assert!(browser_destination("https://evil.com", None).is_err());
        assert!(browser_destination("../login", None).is_err());
        assert!(validate_open_url(&browser_destination("game", Some(1818)).unwrap()).is_ok());
        // Páginas oficiais da conta: constantes da whitelist.
        assert_eq!(
            browser_destination("status", None).unwrap(),
            "https://www.roblox.com/report-appeals"
        );
        assert_eq!(
            browser_destination("settings", None).unwrap(),
            "https://www.roblox.com/my/account"
        );
        assert_eq!(
            browser_destination("security", None).unwrap(),
            "https://www.roblox.com/my/account#!/security"
        );
        for dest in ["status", "settings", "security"] {
            assert!(validate_open_url(&browser_destination(dest, None).unwrap()).is_ok());
        }

        assert_eq!(validate_browser_choice("Edge").unwrap(), "edge");
        assert_eq!(validate_browser_choice(" auto ").unwrap(), "auto");
        assert!(validate_browser_choice("firefox").is_err());
        assert!(validate_browser_choice("edge;rm").is_err());

        assert_eq!(
            account_profile_rel_path("edge", "Conta_Teste1").unwrap(),
            vec!["account-browser-profiles", "edge", "roblox-conta_teste1"]
        );
        assert_eq!(
            account_profile_rel_path("chrome", "conta_dois").unwrap(),
            vec!["account-browser-profiles", "chrome", "roblox-conta_dois"]
        );
        // "auto" não é pasta: o navegador real é resolvido antes.
        assert!(account_profile_rel_path("auto", "conta_dois").is_err());
        assert!(account_profile_rel_path("edge", "../evil").is_err());
    }

    #[test]
    fn state_browser_and_last_account() {
        // app-state.json antigo (sem browser/last_account) continua abrindo.
        let st = parse_state("{}").unwrap();
        assert_eq!(st.settings.browser, "auto");
        assert!(st.last_account.is_none());
        let st = validate_state(AppState {
            settings: Settings {
                browser: "CHROME".into(),
                ..Default::default()
            },
            last_account: Some("conta_um".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(st.settings.browser, "chrome");
        let st = AppState {
            settings: Settings {
                browser: "opera".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(validate_state(st).is_err());
        let st = AppState {
            last_account: Some("nome com espaço".into()),
            ..Default::default()
        };
        assert!(validate_state(st).is_err());
        // Conta antiga sem os campos novos continua parseando, e
        // last_place_id zerado é rejeitado.
        let raw = r#"[{"username":"conta_antiga","group":"Alt"}]"#;
        let parsed = parse_accounts(raw).unwrap();
        assert!(!parsed[0].profile_ready);
        assert!(parsed[0].last_place_id.is_none());
        let mut bad = account("conta_um");
        bad.last_place_id = Some(0);
        assert!(validate_accounts(vec![bad]).is_err());
    }

    #[test]
    fn backup_v3_includes_state_and_old_still_imports() {
        let state = AppState {
            groups: vec!["Principal".into(), "Alt".into()],
            last_account: Some("conta_um".into()),
            settings: Settings {
                browser: "chrome".into(),
                compact: true,
                ..Default::default()
            },
            games: vec![GameEntry {
                place_id: 1818,
                universe_id: Some(13058),
                name: "Crossroads".into(),
                icon_url: None,
                favorite: true,
                last_played: None,
                playing: Some(5),
            }],
        };
        let encrypted =
            encrypt_backup("senha-de-teste-123", vec![account("conta_um")], Some(state)).unwrap();
        let back = decrypt_backup("senha-de-teste-123", &encrypted).unwrap();
        let st = back.state.expect("backup v3 traz o estado");
        assert_eq!(st.groups, vec!["Principal", "Alt"]);
        assert_eq!(st.settings.browser, "chrome");
        assert!(st.settings.compact);
        assert_eq!(st.last_account.as_deref(), Some("conta_um"));
        assert_eq!(st.games.len(), 1);
        assert!(st.games[0].favorite);
        // Estado inválido não entra no backup.
        let bad = AppState {
            settings: Settings {
                browser: "opera".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(
            encrypt_backup("senha-de-teste-123", vec![account("conta_um")], Some(bad)).is_err()
        );
    }

    #[test]
    fn play_history_validated_and_in_backup() {
        let mut a = account("conta_um");
        a.play_history = vec![PlayHistoryEntry {
            place_id: 1818,
            name: "Crossroads".into(),
            icon_url: Some("https://tr.rbxcdn.com/i.png".into()),
            count: 7,
            last_played: Some("2026-12-16T12:00:00.000Z".into()),
        }];
        let encrypted = encrypt_backup("senha-de-teste-123", vec![a], None).unwrap();
        let back = decrypt_backup("senha-de-teste-123", &encrypted).unwrap();
        assert_eq!(back.accounts[0].play_history[0].count, 7);
        assert_eq!(back.accounts[0].play_history[0].place_id, 1818);
        // Ícone fora do CDN e contagem zerada são rejeitados.
        let mut bad = account("conta_dois");
        bad.play_history = vec![PlayHistoryEntry {
            place_id: 1,
            name: "x".into(),
            icon_url: Some("https://evil.com/i.png".into()),
            count: 1,
            last_played: None,
        }];
        assert!(validate_accounts(vec![bad]).is_err());
        let mut bad = account("conta_tres");
        bad.play_history = vec![PlayHistoryEntry {
            place_id: 1,
            name: "x".into(),
            icon_url: None,
            count: 0,
            last_played: None,
        }];
        assert!(validate_accounts(vec![bad]).is_err());
        // Conta antiga sem histórico continua parseando.
        let parsed = parse_accounts(r#"[{"username":"conta_antiga","group":"Alt"}]"#).unwrap();
        assert!(parsed[0].play_history.is_empty());
    }

    #[test]
    fn server_filters_and_sort() {
        let mk = |id: &str, playing: u32, ping: u32| ServerEntry {
            id: id.into(),
            playing,
            max_players: 20,
            ping,
        };
        let all = vec![
            mk("a", 10, 50),
            mk("b", 2, 200),
            mk("c", 5, 80),
            mk("d", 0, 30),
        ];
        let by_players = filter_servers(all.clone(), None, None, None, false);
        assert_eq!(
            by_players.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["d", "b", "c", "a"]
        );
        let by_ping = filter_servers(all.clone(), None, None, None, true);
        assert_eq!(
            by_ping.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["d", "a", "c", "b"]
        );
        let filtered = filter_servers(all, Some(100), Some(1), Some(9), false);
        assert_eq!(
            filtered.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["c"]
        );
    }

    #[test]
    fn created_date_sanitized() {
        assert_eq!(
            sanitize_created("2006-02-27T21:06:40.3Z").as_deref(),
            Some("2006-02-27")
        );
        assert!(sanitize_created("ontem").is_none());
        assert!(sanitize_created("2006/02/27T21:06:40Z").is_none());
        // Só o prefixo de data válido sobrevive; o resto é descartado.
        assert_eq!(
            sanitize_created("2006-02-27<script>").as_deref(),
            Some("2006-02-27")
        );
        assert!(sanitize_created(&"x".repeat(100)).is_none());
    }

    #[test]
    fn wipe_only_touches_own_files() {
        assert!(is_wipe_file_name("accounts.json"));
        assert!(is_wipe_file_name("accounts.json.bak"));
        assert!(is_wipe_file_name("accounts.json.tmp"));
        assert!(is_wipe_file_name("app-state.json"));
        assert!(!is_wipe_file_name("accounts.json.bak2"));
        assert!(!is_wipe_file_name("../accounts.json"));
        assert!(!is_wipe_file_name("outro.json"));
        assert!(!is_wipe_file_name(""));
    }

    #[test]
    fn window_geometry_validated_and_optional() {
        // Estado antigo sem geometria continua abrindo.
        let st = parse_state("{}").unwrap();
        assert!(st.settings.window_width.is_none());
        assert!(!st.settings.window_maximized);
        // Valores sãos sobrevivem; absurdos são descartados.
        let st = validate_state(AppState {
            settings: Settings {
                window_width: Some(1400),
                window_height: Some(900),
                window_x: Some(-100),
                window_y: Some(40),
                window_maximized: true,
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap();
        assert_eq!(st.settings.window_width, Some(1400));
        assert_eq!(st.settings.window_x, Some(-100));
        assert!(st.settings.window_maximized);
        let st = validate_state(AppState {
            settings: Settings {
                window_width: Some(10),
                window_height: Some(99999),
                window_x: Some(99999),
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap();
        assert!(st.settings.window_width.is_none());
        assert!(st.settings.window_height.is_none());
        assert!(st.settings.window_x.is_none());
    }

    #[test]
    fn trending_games_parsed_safely() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"sorts":[
              {"sortId":"filters_v5","games":[]},
              {"sortId":"top-trending","games":[
                {"rootPlaceId":1818,"universeId":13058,"name":"Crossroads","playerCount":42},
                {"rootPlaceId":1818,"universeId":13058,"name":"dup","playerCount":1},
                {"rootPlaceId":0,"universeId":9,"name":"zero"},
                {"rootPlaceId":292439477,"universeId":606849621,"name":"Prison Life","playerCount":9000}
              ]}
            ]}"#,
        )
        .unwrap();
        let games = parse_trending_games(&v);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].place_id, 1818);
        assert_eq!(games[0].playing, Some(42));
        assert_eq!(games[1].name, "Prison Life");
        // JSON inesperado vira lista vazia, nunca panic.
        assert!(parse_trending_games(&serde_json::json!({})).is_empty());
        assert!(parse_trending_games(&serde_json::json!({"sorts": "x"})).is_empty());
    }

    #[test]
    fn alias_and_added_at_validated_and_optional() {
        // Conta antiga sem os campos continua abrindo (serde default).
        let old = r#"[{"username":"conta_um","group":"Principal"}]"#;
        let parsed = parse_accounts(old).unwrap();
        assert!(parsed[0].alias.is_none() && parsed[0].added_at.is_none());
        let mut a = account("conta_um");
        a.alias = Some("Sonin".into());
        a.added_at = Some("2026-12-17T00:00:00.000Z".into());
        assert!(validate_accounts(vec![a.clone()]).is_ok());
        a.alias = Some("x".repeat(41));
        assert!(validate_accounts(vec![a]).is_err());
    }
}
