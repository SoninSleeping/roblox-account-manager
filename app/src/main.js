// Frontend do organizador (v0.6.1).
// Blueprint de segurança: renderização só com createElement/
// textContent/setAttribute — nenhuma inserção de HTML com dados dinâmicos.
// No app Tauri, tudo que é dado/cripto/rede passa pelos comandos Rust.
// No navegador (protótipo), cai pra localStorage com contas fictícias.
import { invoke } from "@tauri-apps/api/core";

const isTauri = "__TAURI_INTERNALS__" in window;
const colors = ["#e8d5ae", "#c9a86a", "#a8c3a0", "#9db4c8", "#c8a2a2", "#b7a6d9"];
const DEFAULT_GROUPS = ["Principal", "Alt", "Storage"];

let accounts = isTauri
  ? []
  : [
      { name: "conta_principal", id: "000000001", group: "Principal", running: true, ram: 2.2, cpu: 8.6, papel: "Jogando · este PC", lastUsed: new Date().toISOString() },
      { name: "alt_de_teste", id: "000000002", group: "Alt", running: false, papel: "AFK · celular", lastUsed: daysAgo(3) },
      { name: "storage_itens", id: "000000003", group: "Storage", running: false, papel: "Storage", lastUsed: daysAgo(24) },
    ];
let settings = { accent: "#e8d5ae", showStats: true, pollSecs: 2, ramAlertGb: 3, closeToTray: true, browser: "auto", compact: false, windowWidth: null, windowHeight: null, windowX: null, windowY: null, windowMaximized: false };
let lastAccount = null; // username da última conta aberta pelo perfil
let profileDirs = {}; // username -> pasta do perfil existe? (só existência, via Rust)
let profileInfo = {}; // username -> {exists, sizeBytes} (só metadados, via Rust)
const favoritesCache = {}; // username -> {available, games} (API pública, sessão atual)
let groups = [...DEFAULT_GROUPS];
let games = []; // {placeId, universeId, name, iconUrl, favorite, lastPlayed, playing}
let searchResults = [];
let trendingGames = []; // "Em alta agora" (API pública, sessão atual)
let trendingLoaded = false;
let trendingLoading = false;
let gameSearchStatus = "idle";
let gameSearchQuery = "";
const quickFilter = { group: "", role: "", profile: "" }; // chips de filtro rápido
let servers = [];
let serverGame = null;
let editingName = null;

const grid = document.getElementById("grid");
let toastTimer = null;

function daysAgo(n) { return new Date(Date.now() - n * 86400000).toISOString(); }
function toast(msg, isError = false) {
  const t = document.getElementById("toast");
  t.textContent = isError || msg.includes("✓") ? msg : "✓ " + msg;
  t.classList.toggle("error", isError);
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove("show"), isError ? 5200 : 2800);
}
function errText(e) { return typeof e === "string" ? e : e?.message || String(e); }
function validAvatar(url) {
  return typeof url === "string" && /^https:\/\/([a-z0-9-]+\.)*rbxcdn\.com\//i.test(url);
}
function lastUsedDays(a) {
  if (!a.lastUsed) return null;
  const d = Math.floor((Date.now() - new Date(a.lastUsed).getTime()) / 86400000);
  return Number.isFinite(d) ? Math.max(0, d) : null;
}
function fmtBytes(n) {
  if (n == null) return "";
  if (n < 1024) return n + " B";
  if (n < 1024 ** 2) return (n / 1024).toFixed(0) + " KB";
  if (n < 1024 ** 3) return (n / 1024 ** 2).toFixed(1).replace(".", ",") + " MB";
  return (n / 1024 ** 3).toFixed(2).replace(".", ",") + " GB";
}
function fmtCount(n) {
  if (n == null) return null;
  return n >= 1000 ? (n / 1000).toFixed(n >= 10000 ? 0 : 1).replace(".", ",") + " mil" : String(n);
}
function fmtCreated(iso) {
  if (!iso) return null;
  const [y, m, d] = iso.split("-");
  return d && m && y ? `desde ${d}/${m}/${y}` : null;
}
async function copyText(text, okMsg) {
  try {
    await navigator.clipboard.writeText(text);
    toast(okMsg);
    return true;
  } catch { /* caminho antigo abaixo */ }
  const ta = document.createElement("textarea");
  ta.value = text;
  ta.className = "copy-buffer";
  document.body.appendChild(ta);
  ta.select();
  let ok = false;
  try { ok = document.execCommand("copy"); } catch { ok = false; }
  ta.remove();
  toast(ok ? okMsg : "Não consegui copiar: " + text, !ok);
  return ok;
}
function fmtPlayers(n) {
  if (n == null) return "";
  return n >= 1000 ? (n / 1000).toFixed(n >= 10000 ? 0 : 1).replace(".", ",") + " mil jogando"
                   : n + " jogando";
}

// ------------------------------------------------------------------
// Persistência (contas + estado: settings/grupos/jogos)
// ------------------------------------------------------------------
function toBackend(a) {
  return {
    username: a.name, display_name: a.displayName ?? null,
    user_id: /^\d+$/.test(a.id ?? "") ? Number(a.id) : null,
    group: a.group, favorite: !!a.fav, last_used: a.lastUsed ?? null,
    notes: a.notes ?? null, role: a.papel ?? null, device: a.device ?? null,
    avatar_url: a.avatarUrl ?? null, profile_ready: !!a.profileReady,
    last_place_id: a.lastPlaceId ?? null,
    banned: !!a.banned, created: a.created ?? null,
    friends_count: a.friendsCount ?? null,
    followers_count: a.followersCount ?? null,
    play_history: (a.playHistory || []).map((h) => ({
      place_id: h.placeId, name: h.name, icon_url: h.iconUrl ?? null,
      count: h.count, last_played: h.lastPlayed ?? null,
    })),
  };
}
function fromBackend(a) {
  return {
    name: a.username, displayName: a.display_name ?? null,
    id: a.user_id != null ? String(a.user_id) : "—",
    avatarUrl: a.avatar_url ?? null, group: a.group, fav: !!a.favorite,
    lastUsed: a.last_used ?? null, notes: a.notes ?? null,
    papel: a.role ?? "", device: a.device ?? null, running: false,
    profileReady: !!a.profile_ready, lastPlaceId: a.last_place_id ?? null,
    banned: !!a.banned, created: a.created ?? null,
    friendsCount: a.friends_count ?? null,
    followersCount: a.followers_count ?? null,
    playHistory: (a.play_history || []).map((h) => ({
      placeId: h.place_id, name: h.name, iconUrl: h.icon_url ?? null,
      count: h.count, lastPlayed: h.last_played ?? null,
    })),
  };
}
function stateToBackend() {
  return {
    settings: {
      accent: settings.accent, show_stats: settings.showStats,
      poll_secs: settings.pollSecs, ram_alert_gb: settings.ramAlertGb,
      close_to_tray: settings.closeToTray, browser: settings.browser,
      compact: !!settings.compact,
      window_width: settings.windowWidth ?? null,
      window_height: settings.windowHeight ?? null,
      window_x: settings.windowX ?? null,
      window_y: settings.windowY ?? null,
      window_maximized: !!settings.windowMaximized,
    },
    last_account: lastAccount,
    groups,
    games: games.map((g) => ({
      place_id: g.placeId, universe_id: g.universeId ?? null, name: g.name,
      icon_url: g.iconUrl ?? null, favorite: !!g.favorite,
      last_played: g.lastPlayed ?? null, playing: g.playing ?? null,
    })),
  };
}
function stateFromBackend(st) {
  const s = st.settings || {};
  settings = {
    accent: s.accent || "#e8d5ae", showStats: s.show_stats !== false,
    pollSecs: s.poll_secs || 2, ramAlertGb: s.ram_alert_gb || 3,
    closeToTray: s.close_to_tray !== false,
    browser: ["edge", "chrome"].includes(s.browser) ? s.browser : "auto",
    compact: !!s.compact,
    windowWidth: s.window_width ?? null, windowHeight: s.window_height ?? null,
    windowX: s.window_x ?? null, windowY: s.window_y ?? null,
    windowMaximized: !!s.window_maximized,
  };
  lastAccount = st.last_account ?? null;
  groups = st.groups?.length ? st.groups : [...DEFAULT_GROUPS];
  games = (st.games || []).map((g) => ({
    placeId: g.place_id, universeId: g.universe_id ?? null, name: g.name,
    iconUrl: g.icon_url ?? null, favorite: !!g.favorite,
    lastPlayed: g.last_played ?? null, playing: g.playing ?? null,
  }));
}
async function persist() {
  if (isTauri) {
    try { await invoke("save_accounts", { accounts: accounts.map(toBackend) }); }
    catch (e) { toast("Não consegui salvar as contas: " + errText(e), true); }
  } else {
    try {
      localStorage.setItem("organizador-contas",
        JSON.stringify(accounts.map(({ running, ram, cpu, ...rest }) => rest)));
    } catch {}
  }
}
let stateTimer = null;
let stateVersion = 0;
function persistState() {
  const version = ++stateVersion;
  clearTimeout(stateTimer);
  stateTimer = setTimeout(async () => {
    if (isTauri) {
      try {
        const saved = await invoke("save_state", { state: stateToBackend() });
        // Só reaplica o retorno se nada mudou no meio do caminho —
        // senão uma edição nova seria revertida pelo save antigo.
        if (version === stateVersion) stateFromBackend(saved);
      } catch (e) { toast("Não consegui salvar as preferências: " + errText(e), true); }
    } else {
      try { localStorage.setItem("organizador-estado", JSON.stringify(stateToBackend())); } catch {}
    }
  }, 250);
}

// ------------------------------------------------------------------
// Render (só createElement/textContent — blueprint)
// ------------------------------------------------------------------
function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}
function emptyState(title, text, actionLabel = null, action = null, name = "") {
  const box = el("div", "empty-state");
  box.setAttribute("role", "status");
  const icon = el("div", "empty-state-icon", "◆");
  icon.setAttribute("aria-hidden", "true");
  box.append(icon, el("h3", null, title), el("p", null, text));
  if (actionLabel) box.appendChild(actionButton("empty-state-action", actionLabel, action, name));
  return box;
}
function loadingState(title, text) {
  const box = emptyState(title, text);
  box.classList.add("loading");
  box.setAttribute("aria-busy", "true");
  return box;
}
function actionButton(className, label, action, name, title) {
  const btn = el("button", className, label);
  btn.type = "button";
  btn.dataset.action = action;
  btn.dataset.name = name;
  if (title) { btn.title = title; btn.setAttribute("aria-label", title); }
  return btn;
}
function avatarEl(a, i) {
  const box = el("div", "avatar");
  const initial = (a.name[0] || "?").toUpperCase();
  if (validAvatar(a.avatarUrl)) {
    box.classList.add("loading");
    const img = document.createElement("img");
    img.loading = "lazy";
    img.addEventListener("load", () => box.classList.remove("loading"));
    img.setAttribute("src", a.avatarUrl);
    img.setAttribute("alt", "Avatar de " + a.name);
    img.addEventListener("error", () => {
      box.classList.remove("loading");
      img.remove();
      box.className = "avatar avatar-color-0";
      box.prepend(document.createTextNode(initial));
    });
    box.appendChild(img);
  } else {
    box.classList.add("avatar-color-" + (i % colors.length));
    box.appendChild(document.createTextNode(initial));
  }
  if (a.running) {
    const dot = el("span", "dot");
    dot.title = "Rodando neste PC";
    box.appendChild(dot);
  }
  return box;
}
function render(animate = false) {
  const q = document.getElementById("search").value.toLowerCase();
  const g = document.getElementById("groupFilter").value;
  let list = accounts.filter((a) =>
    (!g || a.group === g) &&
    (!quickFilter.role || (a.papel || "") === quickFilter.role) &&
    (!quickFilter.profile ||
      (quickFilter.profile === "ready" ? !!a.profileReady : !a.profileReady)) &&
    [a.name, a.displayName || "", a.group, a.notes || ""]
      .some((f) => f.toLowerCase().includes(q)));
  const sort = document.getElementById("sortBy").value;
  if (sort === "name") list = [...list].sort((x, y) => x.name.localeCompare(y.name));
  if (sort === "recent")
    list = [...list].sort((x, y) =>
      (new Date(y.lastUsed || 0).getTime() || 0) - (new Date(x.lastUsed || 0).getTime() || 0));
  renderSearchGames(q);
  document.getElementById("count").textContent =
    accounts.length + " contas salvas" + (isTauri ? "" : " (fictícias, só protótipo)");
  const cards = list.map((a, i) => {
    const days = lastUsedDays(a);
    const lastTxt = days === null ? "sem uso registrado"
      : days === 0 ? "usada hoje"
      : "último uso há " + days + "d" + (days >= 20 ? " ●" : "");
    const isActive = (a.papel || "").includes("este PC");
    const isLast = !!lastAccount && lastAccount.toLowerCase() === a.name.toLowerCase();
    const card = el("article",
      "card" + (a.running ? " is-running" : "") + (a.fav ? " is-fav" : "") +
      (isActive ? " is-active" : "") + (isLast ? " is-last" : "") +
      (animate ? " enter" : ""));
    card.setAttribute("aria-label", "Conta " + (a.displayName || a.name));
    card.appendChild(avatarEl(a, i));
    card.appendChild(el("h3", null, a.displayName || a.name));
    card.appendChild(el("p", null, "@" + a.name + " · ID " + a.id));
    const tag = el("span", "tag" + (isActive ? " active" : ""),
      isActive ? "● conta ativa neste PC" : a.group + (a.running ? " · rodando" : ""));
    card.appendChild(tag);
    if (isLast) card.appendChild(el("span", "tag last", "↩ última conta usada"));
    // Indicador honesto: marcação manual manda; pasta do perfil
    // existir só diz que ele já foi criado (sessão é do navegador).
    const profileTag = a.profileReady
      ? el("span", "tag profile-ready", "🟢 perfil pronto")
      : profileDirs[a.name]
        ? el("span", "tag profile-created", "🟡 perfil criado — confirma o login")
        : el("span", "tag profile-pending", "⚪ primeiro login pendente");
    profileTag.title = a.profileReady
      ? "Tu marcou que já logou neste perfil. A sessão fica no navegador; se o Roblox pedir login de novo, usa Autenticar."
      : "O app não lê a sessão do navegador. Loga na página oficial dentro do perfil e marca “já loguei”.";
    card.appendChild(profileTag);
    if (a.banned) {
      const warn = el("span", "tag banned", "⚠ banida/desativada (API pública)");
      warn.title = "A API pública marca esta conta como banida/desativada. Detalhes e apelação: botão Status da conta, na página oficial dentro do perfil dela.";
      card.appendChild(warn);
    }
    card.appendChild(actionButton("launch", "▶ Jogar nesta conta", "launch", a.name,
      "Escolher o jogo e abrir no perfil de " + a.name + "; o Play lá abre o Player nesta conta"));
    card.appendChild(actionButton("icon browser-btn", "🔑 Autenticar",
      "auth", a.name, "Abrir o perfil de " + a.name + " na página oficial de login"));
    const detail = [fmtCreated(a.created),
      a.friendsCount != null ? fmtCount(a.friendsCount) + " amigos" : null,
      a.followersCount != null ? fmtCount(a.followersCount) + " seguidores" : null,
    ].filter(Boolean).join(" · ");
    if (detail) card.appendChild(el("p", "detail", detail));
    card.appendChild(el("p", null, a.papel || ""));
    if (a.notes) card.appendChild(el("p", "notes", a.notes));
    card.appendChild(el("p", null, lastTxt));
    const stats = el("div", "stats");
    if (a.running && settings.showStats) {
      const ram = el("span", "chip");
      ram.append("▦ ", el("b", null, (a.ram ?? 0).toFixed(1) + " GB"));
      const cpu = el("span", "chip");
      cpu.append("◉ ", el("b", null, (a.cpu ?? 0).toFixed(1) + "%"), " CPU");
      stats.append(ram, cpu);
    } else if (a.running) {
      stats.appendChild(el("span", "chip", "rodando"));
    } else {
      stats.appendChild(el("span", "chip", "fechado"));
    }
    card.appendChild(stats);
    const row = el("div", "row");
    row.append(
      actionButton("icon", "⟳", "refresh", a.name, "Atualizar avatar/skin de " + a.name),
      actionButton("icon", "✎", "edit", a.name, "Editar " + a.name),
      actionButton("icon", a.fav ? "★" : "☆", "fav", a.name, "Favoritar " + a.name),
      actionButton("icon", "🗑", "remove", a.name, "Remover " + a.name),
      actionButton("icon", "ⓘ Detalhes", "detail", a.name,
        "Ver saúde, histórico, perfil e ações de " + a.name + " num painel só")
    );
    card.appendChild(row);
    const row2 = el("div", "row");
    row2.append(
      actionButton("icon", "⧉ Username", "copy-user", a.name,
        "Copiar o username de " + a.name + " pra colar no login oficial")
    );
    card.appendChild(row2);
    card.appendChild(actionButton("icon browser-btn", "🌐 Abrir perfil da conta",
      "browser", a.name,
      "Abre o perfil persistente de " + a.name + " na página inicial oficial; a sessão fica no navegador"));
    card.appendChild(actionButton("icon browser-btn profile-mark",
      a.profileReady ? "✓ Já loguei neste perfil (desmarcar)" : "Marcar: já loguei neste perfil",
      "profile-mark", a.name,
      "Marcação tua de que o login já foi feito no perfil de " + a.name));
    // Histórico local (só o que foi aberto pelo perfil dela NESTE
    // app) — rótulo honesto, sem fingir que é o histórico do Roblox.
    const history = [...(a.playHistory || [])];
    if (history.length) {
      const most = [...history].sort((x, y) => y.count - x.count)[0];
      card.appendChild(el("p", "history-most",
        "🏆 Mais jogado neste app: " + most.name + " (" + most.count + "×)"));
      const recents = [...history]
        .sort((x, y) => (y.lastPlayed || "").localeCompare(x.lastPlayed || ""))
        .slice(0, 4);
      const hrow = el("div", "history-row");
      hrow.appendChild(el("span", "history-label", "Recentes neste app:"));
      for (const h of recents) {
        const btn = actionButton("history-game", null, "history-open", String(h.placeId),
          h.name + " · " + h.count + "× neste app — abrir no perfil de " + a.name);
        btn.dataset.account = a.name;
        if (validAvatar(h.iconUrl)) {
          const img = document.createElement("img");
          img.loading = "lazy";
          img.setAttribute("src", h.iconUrl);
          img.setAttribute("alt", h.name);
          img.addEventListener("error", () => { img.remove(); btn.textContent = "🎮"; });
          btn.appendChild(img);
        } else btn.textContent = "🎮";
        hrow.appendChild(btn);
      }
      card.appendChild(hrow);
    }
    const info = profileInfo[a.name];
    if (info?.exists) {
      card.appendChild(el("p", "profile-size",
        "Perfil no disco: " + fmtBytes(info.sizeBytes)));
    }
    const row3 = el("div", "row");
    row3.append(
      actionButton("icon", "⭐ Favoritos públicos", "fav-public", a.name,
        "Jogos favoritos públicos de " + a.name + " (API pública, sem login)"),
      actionButton("icon", "🧹 Limpar perfil", "clear-profile", a.name,
        "Apagar a pasta do perfil de " + a.name + " (a sessão dela vai junto)")
    );
    card.appendChild(row3);
    const row4 = el("div", "row");
    row4.append(
      actionButton("icon", "🛡 Status da conta", "acct-status", a.name,
        "Abrir Violations & Appeals oficial no perfil de " + a.name + " — avisos/punições aparecem lá, logado; o app não lê nada disso"),
      actionButton("icon", "⚙ Configurações", "acct-settings", a.name,
        "Abrir as configurações oficiais no perfil de " + a.name),
      actionButton("icon", "🔒 Segurança", "acct-security", a.name,
        "Abrir a aba de segurança oficial no perfil de " + a.name)
    );
    card.appendChild(row4);
    // Arrastar pra reordenar (ordem manual, dentro do grupo).
    if (sort === "manual") {
      card.draggable = true;
      card.dataset.dragName = a.name;
      card.title = "Arrasta pra reordenar dentro do grupo";
    }
    return card;
  });
  const add = actionButton("add", null, "add", "", "Adicionar conta");
  add.append(el("b", null, "＋"), document.createTextNode("Adicionar conta"));
  if (cards.length === 0) {
    const hasAccounts = accounts.length > 0;
    const empty = emptyState(
      hasAccounts ? "Nenhuma conta encontrada" : "Nenhuma conta ainda",
      hasAccounts
        ? "Limpe a busca ou remova os filtros para ver suas contas."
        : "Adicione uma conta para organizar perfis e jogos neste PC.",
      "＋ Adicionar conta",
      "add"
    );
    grid.replaceChildren(empty, add);
  } else {
    grid.replaceChildren(...cards, add);
  }
}
function renderSearchGames(q) {
  const box = document.getElementById("searchGames");
  if (!box) return;
  const matches = q
    ? games.filter((g) => g.favorite && g.name.toLowerCase().includes(q)).slice(0, 6)
    : [];
  box.classList.toggle("hidden", !matches.length);
  if (!matches.length) { box.replaceChildren(); return; }
  const panel = el("div", "panel");
  panel.appendChild(el("div", "opt empty", "⭐ Jogos favoritos que casam com a busca:"));
  for (const g of matches) {
    const row = el("div", "opt");
    const txt = el("div", "txt");
    txt.append(el("b", null, g.name),
      el("small", null, [fmtPlayers(g.playing), "PlaceId " + g.placeId].filter(Boolean).join(" · ")));
    row.append(gameIcon(g), txt,
      actionButton("icon game-enter", "👤 No perfil…", "game-profile", String(g.placeId),
        "Abrir " + g.name + " no perfil de uma conta escolhida"),
      actionButton("icon game-enter play", "▶ Entrar", "game-play", String(g.placeId),
        "Entrar em " + g.name + " com a conta logada no Player (roblox://)"));
    panel.appendChild(row);
  }
  box.replaceChildren(panel);
}
// Arrastar pra reordenar dentro do grupo (ordem manual persiste
// na ordem do array de contas).
let dragName = null;
grid.addEventListener("dragstart", (ev) => {
  const card = ev.target.closest("[data-drag-name]");
  if (!card) return;
  dragName = card.dataset.dragName;
  card.classList.add("dragging");
  ev.dataTransfer.effectAllowed = "move";
  try { ev.dataTransfer.setData("text/plain", dragName); } catch {}
});
grid.addEventListener("dragover", (ev) => {
  const card = ev.target.closest("[data-drag-name]");
  if (!card || !dragName || card.dataset.dragName === dragName) return;
  ev.preventDefault();
  ev.dataTransfer.dropEffect = "move";
  for (const c of grid.querySelectorAll(".drag-over")) c.classList.remove("drag-over");
  card.classList.add("drag-over");
});
grid.addEventListener("drop", async (ev) => {
  const card = ev.target.closest("[data-drag-name]");
  if (!card || !dragName) return;
  ev.preventDefault();
  const from = accounts.find((a) => a.name === dragName);
  const to = accounts.find((a) => a.name === card.dataset.dragName);
  dragName = null;
  if (!from || !to || from === to) { render(); return; }
  if (from.group !== to.group) {
    toast("Reordenar é dentro do mesmo grupo — pra trocar de grupo usa Editar", true);
    render();
    return;
  }
  accounts = accounts.filter((a) => a !== from);
  accounts.splice(accounts.indexOf(to), 0, from);
  await persist();
  render();
  toast("Ordem salva");
});
grid.addEventListener("dragend", () => {
  dragName = null;
  for (const c of grid.querySelectorAll(".dragging,.drag-over"))
    c.classList.remove("dragging", "drag-over");
});
// Filtros rápidos (chips): grupo, papel e perfil pronto/pendente,
// combinando com a busca e com o select de grupo.
const ROLE_FILTERS = ["Jogando · este PC", "AFK · celular", "AFK · outro aparelho", "Storage", "Reserva"];
function renderFilterChips() {
  const box = document.getElementById("filterChips");
  if (!box) return;
  const chip = (label, active, apply) => {
    const b = el("button", "filter-chip" + (active ? " on" : ""), label);
    b.setAttribute("aria-pressed", String(active));
    b.onclick = () => { apply(); renderFilterChips(); render(); };
    return b;
  };
  const groupNow = document.getElementById("groupFilter").value;
  const chips = [
    chip("Todas", !groupNow && !quickFilter.role && !quickFilter.profile, () => {
      document.getElementById("groupFilter").value = "";
      quickFilter.role = ""; quickFilter.profile = "";
    }),
    ...groups.map((g) => chip("👥 " + g, groupNow === g, () => {
      document.getElementById("groupFilter").value = groupNow === g ? "" : g;
    })),
    ...ROLE_FILTERS.map((r) => chip(r, quickFilter.role === r, () => {
      quickFilter.role = quickFilter.role === r ? "" : r;
    })),
    chip("🟢 perfil pronto", quickFilter.profile === "ready", () => {
      quickFilter.profile = quickFilter.profile === "ready" ? "" : "ready";
    }),
    chip("⚪ login pendente", quickFilter.profile === "pending", () => {
      quickFilter.profile = quickFilter.profile === "pending" ? "" : "pending";
    }),
  ];
  box.replaceChildren(...chips);
}
// Painel consolidado da conta: saúde pública, histórico local,
// favoritos públicos, perfil e ações — sem poluir o card.
function openAccountDetail(a) {
  document.getElementById("detailTitle").textContent = "Detalhes da conta";
  const body = document.getElementById("detailBody");
  const head = el("div", "detail-head");
  const idx = Math.max(0, accounts.indexOf(a));
  head.appendChild(avatarEl(a, idx));
  const headTxt = el("div");
  headTxt.append(el("h4", null, a.displayName || a.name),
    el("p", null, "@" + a.name + " · ID " + a.id),
    el("p", null, [a.group, a.papel].filter(Boolean).join(" · ")));
  head.appendChild(headTxt);
  const section = (title, rows) => {
    const sec = el("div", "detail-section");
    sec.appendChild(el("h5", null, title));
    const panel = el("div", "panel");
    for (const [b, small] of rows) {
      const row = el("div", "opt");
      const txt = el("div", "txt");
      txt.append(el("b", null, b));
      if (small) txt.appendChild(el("small", null, small));
      row.appendChild(txt);
      panel.appendChild(row);
    }
    sec.appendChild(panel);
    return sec;
  };
  const days = lastUsedDays(a);
  const health = [
    [a.banned ? "⚠ Banida/desativada (API pública)" : "Sem marca de ban na API pública",
     "Avisos/punições de verdade só na página oficial de status, dentro do perfil dela."],
    ["Conta criada", fmtCreated(a.created)?.replace("desde ", "") || "atualiza a conta (⟳) pra buscar"],
    ["Amigos / seguidores públicos",
     [a.friendsCount != null ? fmtCount(a.friendsCount) + " amigos" : null,
      a.followersCount != null ? fmtCount(a.followersCount) + " seguidores" : null]
       .filter(Boolean).join(" · ") || "atualiza a conta (⟳) pra buscar"],
    ["Último uso neste app",
     days === null ? "sem uso registrado" : days === 0 ? "hoje" : "há " + days + " dia(s)"],
  ];
  const history = [...(a.playHistory || [])];
  const most = history.length ? [...history].sort((x, y) => y.count - x.count)[0] : null;
  const recents = [...history]
    .sort((x, y) => (y.lastPlayed || "").localeCompare(x.lastPlayed || ""))
    .slice(0, 5);
  const historyRows = history.length
    ? [["🏆 Mais jogado neste app", most.name + " · " + most.count + "×"],
       ["Recentes neste app", recents.map((h) => h.name).join(" · ")]]
    : [["Histórico local vazio", "Joga pelo perfil dela (▶ Jogar nesta conta) que o histórico aparece aqui."]];
  const favs = favoritesCache[a.name];
  const favRows = [[
    favs ? (favs.available
      ? "⭐ " + favs.games.length + " favorito(s) público(s)"
      : "Favoritos públicos indisponíveis nesta conta")
    : "Favoritos públicos ainda não consultados",
    favs?.available && favs.games.length
      ? favs.games.slice(0, 5).map((g) => g.name).join(" · ")
      : "Lista pública da conta, sem login; privacidade bloqueando = indisponível, sem contorno.",
  ]];
  const info = profileInfo[a.name];
  const profileRows = [
    [a.profileReady ? "🟢 Perfil pronto (tu marcou o login)"
      : profileDirs[a.name] ? "🟡 Perfil criado — confirma o login"
      : "⚪ Primeiro login pendente",
     "A sessão fica no navegador; o app nunca lê cookie/sessão."],
    ["Tamanho do perfil no disco",
     info?.exists ? fmtBytes(info.sizeBytes) : "perfil ainda não criado neste navegador"],
    ["Navegador dos perfis",
     { auto: "Automático (Edge, depois Chrome)", edge: "Microsoft Edge", chrome: "Google Chrome" }[settings.browser]],
  ];
  const actions = el("div", "detail-actions");
  actions.append(
    actionButton("icon", "▶ Jogar nesta conta", "launch", a.name),
    actionButton("icon", "🔑 Autenticar", "auth", a.name),
    actionButton("icon", "🌐 Abrir perfil", "browser", a.name),
    actionButton("icon", "⟳ Atualizar saúde", "refresh", a.name),
    actionButton("icon", "⭐ Favoritos públicos", "fav-public", a.name),
    actionButton("icon", "🛡 Status da conta", "acct-status", a.name),
    actionButton("icon", "⚙ Configurações", "acct-settings", a.name),
    actionButton("icon", "🔒 Segurança", "acct-security", a.name),
    actionButton("icon", "✎ Editar", "edit", a.name)
  );
  const actSec = el("div", "detail-section");
  actSec.append(el("h5", null, "Ações"), actions);
  body.replaceChildren(head,
    section("Saúde pública", health),
    section("Jogos desta conta", [...historyRows, ...favRows]),
    section("Perfil no navegador", profileRows),
    actSec);
  openModal("detailModal");
}
function fillGroupSelects() {
  const filter = document.getElementById("groupFilter");
  const current = filter.value;
  const all = el("option", null, "Todos os grupos");
  all.value = "";
  filter.replaceChildren(all, ...groups.map((g) => {
    const o = el("option", null, g); o.value = g; return o;
  }));
  filter.value = groups.includes(current) ? current : "";
  for (const id of ["newGroup", "importGroup"]) {
    const sel = document.getElementById(id);
    const cur = sel.value;
    sel.replaceChildren(...groups.map((g) => {
      const o = el("option", null, g); o.value = g; return o;
    }));
    if (groups.includes(cur)) sel.value = cur;
  }
}
function renderGroups() {
  fillGroupSelects();
  const cards = groups.map((g, i) => {
    const card = el("article", "card");
    const box = el("div", "avatar", (g[0] || "?").toUpperCase());
    box.classList.add("avatar-color-" + (i % colors.length));
    card.appendChild(box);
    card.appendChild(el("h3", null, g));
    card.appendChild(el("p", null, accounts.filter((a) => a.group === g).length + " conta(s)"));
    card.appendChild(actionButton("launch", "Ver contas", "filter-group", g));
    const row = el("div", "row group-row");
    row.append(
      actionButton("icon", "✎ Renomear", "rename-group", g, "Renomear grupo " + g),
      actionButton("icon", "🗑 Excluir", "delete-group", g, "Excluir grupo " + g)
    );
    card.appendChild(row);
    return card;
  });
  document.getElementById("groupGrid").replaceChildren(...cards);
  renderFilterChips();
}

// ------------------------------------------------------------------
// Games
// ------------------------------------------------------------------
function gameIcon(g) {
  const box = el("div", "game-icon");
  if (validAvatar(g.iconUrl)) {
    box.classList.add("loading");
    const img = document.createElement("img");
    img.loading = "lazy";
    img.setAttribute("src", g.iconUrl);
    img.setAttribute("alt", "");
    img.addEventListener("load", () => box.classList.remove("loading"));
    img.addEventListener("error", () => {
      box.classList.remove("loading");
      img.remove();
      box.textContent = "🎮";
    });
    box.appendChild(img);
  } else box.textContent = "🎮";
  return box;
}
function gameRow(g, kind) {
  const row = el("div", "opt");
  const txt = el("div", "txt");
  txt.append(el("b", null, g.name),
    el("small", null, [kind, fmtPlayers(g.playing), "PlaceId " + g.placeId]
      .filter(Boolean).join(" · ")));
  const saved = games.find((x) => x.placeId === g.placeId);
  const favBtn = actionButton("icon game-enter", saved?.favorite ? "★" : "☆",
    "game-fav", String(g.placeId), "Favoritar " + g.name);
  const srvBtn = actionButton("icon game-enter", "Servidores", "game-servers",
    String(g.placeId), "Ver servidores públicos de " + g.name);
  const playBtn = actionButton("icon game-enter play", "▶ Entrar", "game-play",
    String(g.placeId), "Entrar em " + g.name + " com a conta logada no Player (roblox://)");
  const profileBtn = actionButton("icon game-enter", "👤 No perfil…", "game-profile",
    String(g.placeId), "Abrir " + g.name + " no perfil de uma conta escolhida");
  const copyBtn = actionButton("icon game-enter", "⧉ Link", "game-copy",
    String(g.placeId), "Copiar o link oficial de " + g.name);
  row.append(gameIcon(g), txt, favBtn, srvBtn, copyBtn, profileBtn, playBtn);
  return row;
}
function renderGames() {
  const favs = games.filter((g) => g.favorite);
  const recents = games.filter((g) => !g.favorite)
    .sort((a, b) => (b.lastPlayed || "").localeCompare(a.lastPlayed || ""));
  const list = [...favs.map((g) => gameRow(g, "★ favorito")),
                ...recents.map((g) => gameRow(g, "recente"))];
  document.getElementById("gameList").replaceChildren(
    ...(list.length ? list : [emptyState(
      "Nenhum jogo salvo",
      "Busque um jogo pelo nome ou PlaceId e favorite-o para encontrá-lo aqui.",
      "Ir para busca",
      "focus-game-search"
    )]));
  const trendingBox = document.getElementById("trendingList");
  if (trendingBox) trendingBox.replaceChildren(
    ...(trendingGames.length
      ? trendingGames.map((g) => gameRow(g, "🔥 em alta"))
      : [trendingLoading
          ? loadingState("Carregando em alta", "Consultando os jogos populares públicos.")
          : trendingLoaded
            ? emptyState("Em alta indisponível", "A lista pública não voltou agora. Tente atualizar.")
            : emptyState("Veja os jogos em alta", "Abra esta aba para carregar a lista pública.")]));
  const searchQuery = document.getElementById("placeSearch").value.trim();
  const searchMessage = searchQuery === gameSearchQuery ? gameSearchStatus : "idle";
  const searchEmpty = searchMessage === "loading"
    ? loadingState("Buscando jogos", "Consultando os jogos públicos do Roblox.")
    : searchMessage === "error"
      ? emptyState("Busca indisponível", "Não foi possível concluir a busca. Tente novamente.",
          "Tentar de novo", "search-game")
      : searchMessage === "empty"
        ? emptyState("Nenhum jogo encontrado", "Confira o nome ou o PlaceId e tente outra busca.",
            "Limpar busca", "reset-game-search")
        : emptyState("Comece uma busca", searchQuery
            ? "Pressione Buscar para procurar este nome ou PlaceId."
            : "Digite o nome do jogo ou o PlaceId para encontrar resultados reais.",
          searchQuery ? "Buscar jogo" : "Ir para busca",
          searchQuery ? "search-game" : "focus-game-search");
  const currentSearchResults = searchMessage === "results" ? searchResults : [];
  document.getElementById("searchResults").replaceChildren(
    ...(currentSearchResults.length
      ? currentSearchResults.map((g) => gameRow(g, ""))
      : [searchEmpty]));
  document.getElementById("serverTitle").textContent =
    serverGame ? "Servidores públicos — " + serverGame.name : "Servidores públicos";
  const num = (id) => {
    const v = document.getElementById(id)?.value;
    const n = v === "" || v == null ? null : Number(v);
    return Number.isFinite(n) && n >= 0 ? n : null;
  };
  const maxPing = num("serverMaxPing");
  const minPlayers = num("serverMinPlayers");
  const maxPlayers = num("serverMaxPlayers");
  const byPing = document.getElementById("serverSort")?.value === "ping";
  const visible = servers
    .filter((sv) => (maxPing == null || sv.ping <= maxPing) &&
      (minPlayers == null || sv.playing >= minPlayers) &&
      (maxPlayers == null || sv.playing <= maxPlayers))
    .sort((x, y) => byPing ? (x.ping - y.ping || x.playing - y.playing)
                           : (x.playing - y.playing || x.ping - y.ping));
  const countEl = document.getElementById("serverCount");
  if (countEl) countEl.textContent = servers.length
    ? visible.length + " de " + servers.length + " servidor(es)" : "";
  document.getElementById("serverList").replaceChildren(
    ...(visible.length
      ? visible.map((sv) => {
          const row = el("div", "opt");
          const txt = el("div", "txt");
          txt.append(el("b", null, sv.playing + "/" + sv.maxPlayers + " jogadores"),
            el("small", null, "ping " + sv.ping + " ms · " + sv.id.slice(0, 8) + "…"));
          row.append(txt,
            actionButton("icon game-enter", "⧉ Link", "server-copy", sv.id,
              "Copiar o link deste servidor"),
            actionButton("icon game-enter play", "▶ Entrar",
              "server-join", sv.id, "Entrar neste servidor"));
          return row;
        })
      : [servers.length
          ? emptyState("Nenhum servidor corresponde", "Afrouxe o limite de ping ou a faixa de jogadores.")
          : emptyState(
              "Escolha um jogo",
              "Abra “Servidores” em um jogo para ver os servidores públicos disponíveis.",
              "Ver favoritos",
              "focus-favorites"
            )]));
}
function rememberGame(g, favorite) {
  const existing = games.find((x) => x.placeId === g.placeId);
  if (existing) {
    Object.assign(existing, { name: g.name, iconUrl: g.iconUrl ?? existing.iconUrl,
      universeId: g.universeId ?? existing.universeId, playing: g.playing ?? existing.playing });
    if (favorite != null) existing.favorite = favorite;
    return existing;
  }
  const entry = { ...g, favorite: !!favorite, lastPlayed: null };
  games.push(entry);
  return entry;
}
async function searchGame() {
  const q = document.getElementById("placeSearch").value.trim();
  if (!q) return toast("Digita um nome ou PlaceId primeiro", true);
  if (!isTauri) return toast("Busca real só no app instalado");
  const btn = document.getElementById("searchGame");
  btn.disabled = true;
  btn.textContent = "Buscando…";
  gameSearchQuery = q;
  gameSearchStatus = "loading";
  searchResults = [];
  renderGames();
  try {
    searchResults = (await invoke("search_games", { query: q })).map((g) => ({
      placeId: g.place_id, universeId: g.universe_id, name: g.name,
      iconUrl: g.icon_url, favorite: false, lastPlayed: null, playing: g.playing,
    }));
    gameSearchStatus = searchResults.length ? "results" : "empty";
    toast(searchResults.length ? searchResults.length + " jogo(s) encontrado(s)"
                               : "Nenhum jogo encontrado", !searchResults.length);
  } catch (e) {
    gameSearchStatus = "error";
    toast("Busca falhou: " + errText(e), true);
  } finally {
    btn.disabled = false;
    btn.textContent = "Buscar";
    renderGames();
  }
}
async function loadTrending() {
  if (trendingLoading) return;
  trendingLoading = true;
  renderGames();
  if (!isTauri) {
    trendingLoading = false;
    trendingLoaded = true;
    renderGames();
    return;
  }
  const btn = document.getElementById("refreshTrending");
  if (btn) { btn.disabled = true; btn.textContent = "Buscando…"; }
  try {
    trendingGames = (await invoke("trending_games")).map((g) => ({
      placeId: g.place_id, universeId: g.universe_id, name: g.name,
      iconUrl: g.icon_url, favorite: false, lastPlayed: null, playing: g.playing,
    }));
    trendingLoading = false;
    trendingLoaded = true;
    renderGames();
  } catch (e) {
    trendingLoading = false;
    trendingLoaded = true;
    renderGames();
    toast("Em alta indisponível agora: " + errText(e), true);
  } finally {
    if (btn) { btn.disabled = false; btn.textContent = "⟳ Atualizar"; }
  }
}
async function playGame(g, serverId = null) {
  if (!isTauri) return toast("Protótipo: abriria o Roblox oficial neste jogo");
  try {
    await invoke("join_game", {
      placeId: String(g.placeId), gameInstanceId: serverId, linkCode: null,
    });
    const entry = rememberGame(g);
    entry.lastPlayed = new Date().toISOString();
    persistState();
    renderGames();
    toast("Abrindo " + g.name + " no Roblox oficial…");
  } catch (e) {
    toast("Não consegui entrar: " + errText(e), true);
  }
}

// ------------------------------------------------------------------
// Contas: ações
// ------------------------------------------------------------------
async function resolveInto(a) {
  // Com ID salvo, consulta pelo ID: detecta username/display name
  // mudados e banida/desativada. Sem ID, resolve pelo username.
  const hasId = /^\d+$/.test(a.id ?? "") && a.id !== "0";
  const r = hasId
    ? await invoke("account_health", { userId: Number(a.id) })
    : await invoke("resolve_account", { username: a.name });
  const changes = [];
  if (r.username !== a.name) {
    if (accounts.some((x) => x !== a && x.name.toLowerCase() === r.username.toLowerCase())) {
      changes.push("username atual é " + r.username + ", mas já existe outra conta com esse nome aqui — mantive o nome antigo no card");
    } else {
      changes.push("username mudou: " + a.name + " → " + r.username);
      if (lastAccount === a.name) lastAccount = r.username;
      a.name = r.username;
    }
  }
  if (r.display_name && a.displayName && r.display_name !== a.displayName)
    changes.push("display name mudou: " + a.displayName + " → " + r.display_name);
  a.displayName = r.display_name ?? a.displayName ?? null;
  a.id = String(r.user_id);
  if (r.avatar_url) a.avatarUrl = r.avatar_url;
  if (r.banned && !a.banned) changes.push("⚠ a API pública agora marca a conta como banida/desativada");
  a.banned = !!r.banned;
  a.created = r.created ?? a.created ?? null;
  a.friendsCount = r.friends_count ?? a.friendsCount ?? null;
  a.followersCount = r.followers_count ?? a.followersCount ?? null;
  return { ...r, changes };
}
const refreshing = new Set();
async function refreshAvatar(a, silent = false) {
  if (!isTauri) return toast("Avatar real só no app instalado");
  if (refreshing.has(a.name)) return false;
  refreshing.add(a.name);
  try {
    const r = await resolveInto(a);
    await persist();
    render();
    if (!silent)
      toast(r.changes?.length ? a.name + ": " + r.changes.join("; ")
                              : "Conta " + a.name + " atualizada (avatar e saúde pública)",
        !!r.changes?.some((c) => c.includes("banida")));
    return true;
  } catch (e) {
    if (!silent) toast("Não consegui buscar o avatar: " + errText(e), true);
    return false;
  } finally { refreshing.delete(a.name); }
}
async function openOfficial(page, label) {
  if (!isTauri) { toast("Protótipo: abriria " + label); return true; }
  try {
    await invoke("open_official_page", { page });
    return true;
  } catch (e) {
    toast("Não consegui abrir: " + errText(e), true);
    return false;
  }
}
async function copyUsername(a) {
  await copyText(a.name, "Username " + a.name + " copiado — cola no login oficial");
}
async function markActive(a) {
  for (const acc of accounts) {
    if (acc !== a && (acc.papel || "").includes("este PC")) acc.papel = "Reserva";
  }
  a.papel = "Jogando · este PC";
  await persist();
  render();
}
async function officialLogin(a) {
  if (!(await openOfficial("login", "o login oficial do Roblox"))) return;
  toast("Login oficial aberto — digita a senha lá, na página do Roblox");
  if (!(a.papel || "").includes("este PC") &&
      confirm(`Marcar ${a.name} como a conta ativa deste PC? A ativa atual vira "Reserva".`)) {
    await markActive(a);
    toast(a.name + " agora é a conta ativa deste PC");
  }
}
// Abre o perfil persistente da conta no destino pedido
// ("home" | "login" | "game"). A sessão é do navegador; o app só
// lança o navegador certo no perfil certo.
async function openAccountBrowser(a, destination = "home", game = null) {
  if (!isTauri) {
    toast("Protótipo: abriria o perfil de " + a.name +
      (game ? " na página de " + game.name : destination === "login" ? " no login oficial" : " na página inicial"));
    return true;
  }
  const args = {
    username: a.name, destination,
    placeId: game ? String(game.placeId) : null,
    browser: settings.browser,
  };
  try {
    await invoke("open_account_browser", args);
  } catch (e) {
    const msg = errText(e);
    // Navegador escolhido não existe: oferece o automático.
    if (settings.browser !== "auto" && msg.includes("não encontrado") &&
        confirm(msg + ". Abrir com o navegador automático (Edge, depois Chrome)?")) {
      try { await invoke("open_account_browser", { ...args, browser: "auto" }); }
      catch (e2) { toast(errText(e2), true); return false; }
    } else if (msg.includes("não encontrado")) {
      toast(msg + " — abrindo o login oficial padrão", true);
      await officialLogin(a);
      return false;
    } else {
      toast(msg, true);
      return false;
    }
  }
  a.lastUsed = new Date().toISOString();
  lastAccount = a.name;
  if (game) {
    a.lastPlaceId = game.placeId;
    const entry = rememberGame(game);
    entry.lastPlayed = new Date().toISOString();
    // Histórico local desta conta NESTE app (contagem + último
    // acesso) — é o que alimenta "mais jogado/recentes neste app".
    a.playHistory = a.playHistory || [];
    const hist = a.playHistory.find((h) => h.placeId === game.placeId);
    if (hist) {
      hist.count += 1;
      hist.name = game.name;
      hist.iconUrl = game.iconUrl ?? hist.iconUrl;
      hist.lastPlayed = new Date().toISOString();
    } else {
      a.playHistory.push({ placeId: game.placeId, name: game.name,
        iconUrl: game.iconUrl ?? null, count: 1,
        lastPlayed: new Date().toISOString() });
    }
    a.playHistory = a.playHistory
      .sort((x, y) => (y.lastPlayed || "").localeCompare(x.lastPlayed || ""))
      .slice(0, 50);
    persistState();
    renderGames();
  }
  await persist();
  persistState();
  render();
  refreshProfileDirs();
  toast(game
    ? "Página de " + game.name + " aberta no perfil de " + a.name + " — aperta Play lá e o Player abre nesta conta"
    : destination === "login"
      ? "Perfil de " + a.name + " aberto no login oficial — loga lá e depois marca “já loguei” no card"
      : destination === "status"
        ? "Status oficial de " + a.name + " aberto no perfil dela — avisos/punições aparecem lá, logado; o app não lê nem guarda isso"
        : destination === "settings" || destination === "security"
          ? "Página oficial aberta no perfil de " + a.name + " — o app não lê nem guarda nada dela"
          : "Perfil de " + a.name + " aberto — a sessão fica no navegador");
  return true;
}
// Só existência da pasta do perfil (Rust não lê conteúdo/sessão).
async function refreshProfileDirs() {
  if (!isTauri) return;
  let changed = false;
  for (const a of accounts) {
    try {
      const exists = await invoke("account_profile_status",
        { username: a.name, browser: settings.browser });
      if (profileDirs[a.name] !== exists) { profileDirs[a.name] = exists; changed = true; }
      const info = await invoke("account_profile_info",
        { username: a.name, browser: settings.browser });
      const mapped = { exists: !!info.exists, sizeBytes: info.size_bytes };
      if (JSON.stringify(profileInfo[a.name]) !== JSON.stringify(mapped)) {
        profileInfo[a.name] = mapped;
        changed = true;
      }
    } catch { /* indicador é opcional */ }
  }
  if (changed && !document.getElementById("view-accounts").classList.contains("hidden"))
    render();
}
// Favoritos públicos da conta (API pública, sem login). Se a
// privacidade bloquear, mostra indisponível — sem contornar nada.
async function openPublicFavorites(a) {
  document.getElementById("favoritesTitle").textContent =
    "⭐ Favoritos públicos de " + a.name;
  const text = document.getElementById("favoritesText");
  const box = document.getElementById("favoritesList");
  text.textContent = "Consultando a API pública do Roblox (sem login)…";
  box.replaceChildren();
  openModal("favoritesModal");
  if (!isTauri) {
    text.textContent = "Favoritos públicos reais só no app instalado.";
    return;
  }
  if (!/^\d+$/.test(a.id ?? "")) {
    text.textContent = "Atualiza a conta primeiro (⟳ no card) pra pegar o ID dela.";
    return;
  }
  try {
    let data = favoritesCache[a.name];
    if (!data) {
      const r = await invoke("account_favorite_games", { userId: Number(a.id) });
      data = {
        available: !!r.available,
        games: (r.games || []).map((g) => ({
          placeId: g.place_id, universeId: g.universe_id, name: g.name,
          iconUrl: g.icon_url, favorite: true, lastPlayed: null, playing: g.playing,
        })),
      };
      favoritesCache[a.name] = data;
    }
    if (!data.available) {
      text.textContent = "Favoritos públicos indisponíveis nesta conta — a privacidade dela bloqueia essa lista. O app não tenta contornar com sessão/cookie.";
      return;
    }
    text.textContent = data.games.length
      ? "Jogos que " + a.name + " favoritou no Roblox (lista pública da conta). Abrir no perfil dela registra no histórico local deste app."
      : a.name + " não tem jogos favoritos públicos.";
    box.replaceChildren(...data.games.map((g) => {
      const row = el("div", "opt");
      const txt = el("div", "txt");
      txt.append(el("b", null, g.name),
        el("small", null, [fmtPlayers(g.playing), "PlaceId " + g.placeId].filter(Boolean).join(" · ")));
      const open = actionButton("icon game-enter play", "▶ No perfil dela",
        "fav-open", String(g.placeId), "Abrir " + g.name + " no perfil de " + a.name);
      open.dataset.account = a.name;
      const copy = actionButton("icon game-enter", "⧉ Link", "game-copy",
        String(g.placeId), "Copiar o link oficial de " + g.name);
      copy.dataset.gameName = g.name;
      row.append(gameIcon(g), txt, copy, open);
      return row;
    }));
  } catch (e) {
    text.textContent = "Não consegui consultar agora: " + errText(e);
  }
}
// Jogar por conta: escolhe o jogo (favoritos/recentes/último da
// conta) e abre a página oficial dele no perfil dela.
function openPlayModal(a) {
  document.getElementById("playTitle").textContent = "Jogar como " + a.name;
  document.getElementById("playText").textContent =
    "Escolhe o jogo: a página oficial dele abre no perfil de " + a.name +
    " e o Play de lá inicia o Roblox Player nesta conta. " +
    (a.profileReady ? "" : "Se ainda não logou neste perfil, usa Autenticar no card primeiro.");
  const favs = games.filter((g) => g.favorite);
  const recents = games.filter((g) => !g.favorite)
    .sort((x, y) => (y.lastPlayed || "").localeCompare(x.lastPlayed || ""));
  const ordered = [...favs, ...recents];
  const last = ordered.find((g) => g.placeId === a.lastPlaceId);
  const list = last ? [last, ...ordered.filter((g) => g !== last)] : ordered;
  const box = document.getElementById("playGameList");
  box.replaceChildren(...(list.length
    ? list.map((g) => {
        const row = el("div", "opt");
        const txt = el("div", "txt");
        txt.append(el("b", null, g.name),
          el("small", null, [g === last ? "último jogo desta conta" : g.favorite ? "★ favorito" : "recente",
            fmtPlayers(g.playing)].filter(Boolean).join(" · ")));
        const btn = actionButton("icon game-enter play", "▶ Abrir no perfil",
          "play-in-profile", String(g.placeId), "Abrir " + g.name + " no perfil de " + a.name);
        btn.dataset.account = a.name;
        row.append(gameIcon(g), txt, btn);
        return row;
      })
    : [el("div", "opt empty",
        "Nenhum jogo salvo ainda — busca na aba Jogos, ou abre a página inicial no perfil e escolhe lá.")]));
  document.getElementById("playHome").onclick = async () => {
    document.getElementById("playModal").close();
    await openAccountBrowser(a, "home");
  };
  openModal("playModal");
}
// Da aba Jogos: escolher a conta cujo perfil abre o jogo.
function openAccountPicker(game) {
  document.getElementById("accountPickTitle").textContent =
    "Abrir " + game.name + " no perfil de qual conta?";
  const box = document.getElementById("accountPickList");
  box.replaceChildren(...(accounts.length
    ? accounts.map((a) => {
        const row = el("div", "opt");
        const txt = el("div", "txt");
        txt.append(el("b", null, a.displayName || a.name),
          el("small", null, "@" + a.name + " · " +
            (a.profileReady ? "🟢 perfil pronto"
              : profileDirs[a.name] ? "🟡 perfil criado — confirma o login"
              : "⚪ primeiro login pendente") +
            (lastAccount === a.name ? " · ↩ última usada" : "")));
        const btn = actionButton("icon game-enter play", "▶ Abrir",
          "pick-account", a.name, "Abrir " + game.name + " no perfil de " + a.name);
        btn.dataset.placeId = String(game.placeId);
        row.append(txt, btn);
        return row;
      })
    : [el("div", "opt empty", "Nenhuma conta salva ainda — adiciona uma na aba Contas.")]));
  openModal("accountPickModal");
}
function openModal(id, ev) {
  const modal = document.getElementById(id);
  modal.classList.remove("pop");
  void modal.offsetWidth;
  modal.classList.add("pop");
  modal.showModal();
}
function openAccountModal(a = null, ev = null) {
  editingName = a?.name ?? null;
  document.getElementById("modalTitle").textContent =
    a ? "Editar conta" : "Adicionar conta";
  const user = document.getElementById("newUser");
  user.value = a?.name ?? "";
  user.disabled = !!a;
  fillGroupSelects();
  document.getElementById("newGroup").value = a?.group ?? groups[0];
  document.getElementById("newRole").value = a?.papel || "Jogando · este PC";
  document.getElementById("newNotes").value = a?.notes ?? "";
  document.getElementById("confirmAdd").textContent =
    a ? "Salvar alterações" : "＋ Adicionar conta";
  openModal("modal", ev);
}

document.addEventListener("click", async (ev) => {
  const btn = ev.target.closest("[data-action]");
  if (btn) {
    // Ação a partir do painel de detalhes fecha o painel antes
    // (outro modal/página vai abrir por cima).
    if (btn.closest("#detailModal") &&
        ["launch", "auth", "browser", "fav-public", "acct-status",
         "acct-settings", "acct-security", "edit"].includes(btn.dataset.action))
      document.getElementById("detailModal").close();
    const { action, name } = btn.dataset;
    const a = accounts.find((x) => x.name === name);
    const placeId = Number(name);
    const game = [...searchResults, ...trendingGames, ...games].find((g) => g.placeId === placeId);
    if (action === "add") openAccountModal(null, ev);
    else if (action === "focus-game-search") {
      document.getElementById("placeSearch").focus();
      document.getElementById("placeSearch").select();
    }
    else if (action === "search-game") searchGame();
    else if (action === "reset-game-search") {
      document.getElementById("placeSearch").value = "";
      gameSearchStatus = "idle";
      gameSearchQuery = "";
      searchResults = [];
      renderGames();
      document.getElementById("placeSearch").focus();
    }
    else if (action === "focus-favorites") {
      document.getElementById("gameList").scrollIntoView({
        behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
        block: "start",
      });
    }
    else if (action === "edit" && a) openAccountModal(a, ev);
    else if (action === "filter-group") {
      document.getElementById("groupFilter").value = name;
      document.querySelector('[data-view="accounts"]').click();
      render(true);
    } else if (action === "rename-group") {
      const novo = prompt("Novo nome do grupo:", name)?.trim();
      if (!novo || novo === name) return;
      if (novo.length > 40) return toast("Nome de grupo longo demais (máx. 40)", true);
      if (groups.some((g) => g.toLowerCase() === novo.toLowerCase()))
        return toast("Já existe um grupo com esse nome", true);
      groups = groups.map((g) => (g === name ? novo : g));
      for (const acc of accounts) if (acc.group === name) acc.group = novo;
      persistState(); await persist(); renderGroups(); render();
      toast("Grupo renomeado pra " + novo);
    } else if (action === "delete-group") {
      if (groups.length <= 1) return toast("Precisa sobrar pelo menos um grupo", true);
      const destino = groups.find((g) => g !== name);
      const n = accounts.filter((x) => x.group === name).length;
      if (!confirm(`Excluir o grupo ${name}?` + (n ? ` As ${n} conta(s) vão pra ${destino}.` : ""))) return;
      groups = groups.filter((g) => g !== name);
      for (const acc of accounts) if (acc.group === name) acc.group = destino;
      persistState(); await persist(); renderGroups(); render();
      toast("Grupo " + name + " excluído");
    } else if (a && action === "fav") {
      a.fav = !a.fav; await persist(); render();
    } else if (a && action === "remove") {
      if (!confirm(`Remover ${a.name} do organizador? (não apaga a conta do Roblox)`)) return;
      accounts = accounts.filter((x) => x.name !== name);
      if (lastAccount === name) { lastAccount = null; persistState(); }
      await persist(); render(); renderGroups();
      toast(name + " removida");
    } else if (a && action === "refresh") {
      btn.textContent = "…";
      await refreshAvatar(a);
    } else if (a && action === "detail") openAccountDetail(a);
    else if (a && action === "launch") openPlayModal(a);
    else if (a && action === "fav-public") await openPublicFavorites(a);
    else if (a && action === "acct-status") await openAccountBrowser(a, "status");
    else if (a && action === "acct-settings") await openAccountBrowser(a, "settings");
    else if (a && action === "acct-security") await openAccountBrowser(a, "security");
    else if (a && action === "clear-profile") {
      const size = profileInfo[a.name]?.exists
        ? " (" + fmtBytes(profileInfo[a.name].sizeBytes) + " no disco)" : "";
      if (!confirm("Limpar o perfil de " + a.name + size + "? Apaga só a pasta do perfil desta conta, incluindo a sessão guardada pelo navegador nela — próxima abertura pede login de novo. As outras contas não são tocadas.")) return;
      if (!isTauri) return toast("Protótipo: limparia o perfil de " + a.name);
      btn.disabled = true;
      try {
        const removed = await invoke("clear_account_profile",
          { username: a.name, browser: settings.browser });
        a.profileReady = false;
        delete profileDirs[a.name];
        delete profileInfo[a.name];
        await persist();
        render();
        refreshProfileDirs();
        toast(removed ? "Perfil de " + a.name + " apagado — loga de novo no próximo uso"
                      : "Nenhum perfil encontrado pra " + a.name);
      } catch (e) { toast(errText(e), true); }
      finally { btn.disabled = false; }
    } else if (action === "history-open") {
      const acc = accounts.find((x) => x.name === btn.dataset.account);
      const hist = acc?.playHistory?.find((h) => h.placeId === placeId);
      if (acc && hist)
        await openAccountBrowser(acc, "game",
          { placeId: hist.placeId, name: hist.name, iconUrl: hist.iconUrl });
    } else if (action === "fav-open") {
      const acc = accounts.find((x) => x.name === btn.dataset.account);
      const g = (favoritesCache[btn.dataset.account]?.games || [])
        .find((x) => x.placeId === placeId);
      document.getElementById("favoritesModal").close();
      if (acc && g) await openAccountBrowser(acc, "game", g);
    } else if (action === "game-copy") {
      const gname = game?.name || btn.dataset.gameName || "jogo";
      await copyText("https://www.roblox.com/games/" + placeId,
        "Link oficial de " + gname + " copiado");
    } else if (action === "server-copy" && serverGame) {
      await copyText(
        "roblox://placeId=" + serverGame.placeId + "&gameInstanceId=" + name,
        "Link do servidor copiado (entra com a conta logada no Player)");
    }
    else if (a && action === "copy-user") await copyUsername(a);
    else if (a && action === "login") await officialLogin(a);
    else if (a && action === "auth") await openAccountBrowser(a, "login");
    else if (a && action === "browser") await openAccountBrowser(a, "home");
    else if (a && action === "profile-mark") {
      a.profileReady = !a.profileReady;
      await persist();
      render();
      toast(a.profileReady
        ? a.name + ": perfil marcado como pronto 🟢"
        : a.name + ": marcação de login removida");
    } else if (action === "play-in-profile") {
      const acc = accounts.find((x) => x.name === btn.dataset.account);
      const g = games.find((x) => x.placeId === placeId);
      document.getElementById("playModal").close();
      if (acc && g) await openAccountBrowser(acc, "game", g);
    } else if (game && action === "game-profile") {
      openAccountPicker(game);
    } else if (action === "pick-account") {
      const acc = accounts.find((x) => x.name === name);
      const g = [...searchResults, ...trendingGames, ...games]
        .find((x) => x.placeId === Number(btn.dataset.placeId));
      document.getElementById("accountPickModal").close();
      if (acc && g) await openAccountBrowser(acc, "game", g);
    }
    else if (game && action === "game-play") await playGame(game);
    else if (game && action === "game-fav") {
      const entry = rememberGame(game);
      entry.favorite = !entry.favorite;
      persistState(); renderGames();
      toast(entry.favorite ? game.name + " favoritado ★" : game.name + " desfavoritado");
    } else if (game && action === "game-servers") {
      if (!isTauri) return toast("Servidores reais só no app instalado");
      btn.disabled = true; btn.textContent = "Buscando…";
      try {
        servers = (await invoke("list_servers", { placeId: String(game.placeId) }))
          .map((s) => ({ id: s.id, playing: s.playing, maxPlayers: s.max_players, ping: s.ping }));
        serverGame = game;
        renderGames();
        toast(servers.length ? servers.length + " servidor(es) público(s)"
                             : "Nenhum servidor público agora", !servers.length);
      } catch (e) { toast("Não consegui listar servidores: " + errText(e), true); }
      finally { btn.disabled = false; btn.textContent = "Servidores"; }
    } else if (action === "server-join" && serverGame) {
      await playGame(serverGame, name);
    }
    return;
  }
  const closeBtn = ev.target.closest("[data-close]");
  if (closeBtn) document.getElementById(closeBtn.dataset.close).close();
  const accent = ev.target.closest("[data-accent]");
  if (accent) {
    settings.accent = accent.dataset.accent;
    applySettings();
    persistState();
    toast("Tema salvo");
  }
  const setting = ev.target.closest("[data-setting]");
  if (setting) {
    const key = setting.dataset.setting;
    settings[key] = !settings[key];
    applySettings();
    persistState();
    render();
    toast("Preferência salva");
  }
});

document.getElementById("confirmAdd").onclick = async (ev) => {
  const group = document.getElementById("newGroup").value;
  const papel = document.getElementById("newRole").value;
  const notes = document.getElementById("newNotes").value.trim() || null;
  if (editingName) {
    const a = accounts.find((x) => x.name === editingName);
    if (a) Object.assign(a, { group, papel, notes });
    editingName = null;
    await persist();
    document.getElementById("modal").close();
    render(); renderGroups();
    return toast("Conta atualizada");
  }
  const name = document.getElementById("newUser").value.trim();
  if (!name) return toast("Digita um username primeiro", true);
  if (accounts.some((a) => a.name.toLowerCase() === name.toLowerCase()))
    return toast("Essa conta já está na lista", true);
  const a = { name, id: "—", group, papel, notes, running: false, lastUsed: null };
  ev.target.disabled = true;
  if (isTauri) {
    try { await resolveInto(a); }
    catch (e) { toast("Adicionei sem avatar: " + errText(e), true); }
  }
  ev.target.disabled = false;
  accounts.push(a);
  await persist();
  document.getElementById("newUser").value = "";
  document.getElementById("modal").close();
  render(); renderGroups();
  document.getElementById("addedTitle").textContent = a.name + " salva ✓";
  document.getElementById("addedText").textContent =
    "Só o username ficou salvo aqui — a senha nunca entra neste app. " +
    "Autentica no perfil dela: loga uma vez na página oficial dentro " +
    "daquele perfil e a sessão fica no navegador. Depois o Jogar abre " +
    "o Player direto nessa conta, e tu marca “já loguei” no card.";
  document.getElementById("addedLogin").onclick = async () => {
    document.getElementById("addedModal").close();
    await officialLogin(a);
  };
  document.getElementById("addedCopy").onclick = () => copyUsername(a);
  document.getElementById("addedBrowser").onclick = async () => {
    document.getElementById("addedModal").close();
    await openAccountBrowser(a, "login");
  };
  openModal("addedModal");
};
document.getElementById("importUsers").onclick = (ev) => {
  fillGroupSelects();
  openModal("importModal", ev);
};
document.getElementById("confirmImport").onclick = async (ev) => {
  const lines = document.getElementById("importText").value
    .split(/\r?\n/).map((l) => l.trim()).filter(Boolean).slice(0, 50);
  if (!lines.length) return toast("Cola pelo menos um username", true);
  const group = document.getElementById("importGroup").value;
  const papel = document.getElementById("importRole").value;
  ev.target.disabled = true;
  let added = 0, skipped = 0;
  for (const name of lines) {
    if (!/^[A-Za-z0-9_]{3,20}$/.test(name) ||
        accounts.some((a) => a.name.toLowerCase() === name.toLowerCase())) {
      skipped++; continue;
    }
    const a = { name, id: "—", group, papel, notes: null, running: false, lastUsed: null };
    if (isTauri) {
      try { await resolveInto(a); } catch { /* entra sem avatar */ }
      await new Promise((r) => setTimeout(r, 450));
    }
    accounts.push(a);
    added++;
  }
  ev.target.disabled = false;
  await persist();
  document.getElementById("importText").value = "";
  document.getElementById("importModal").close();
  render(true); renderGroups();
  toast(`Importadas ${added} conta(s)` + (skipped ? `, ${skipped} pulada(s)` : ""), added === 0);
};
document.getElementById("createGroup").onclick = () => {
  const input = document.getElementById("newGroupName");
  const name = input.value.trim();
  if (!name) return toast("Digita um nome pro grupo", true);
  if (name.length > 40) return toast("Nome de grupo longo demais (máx. 40)", true);
  if (groups.some((g) => g.toLowerCase() === name.toLowerCase()))
    return toast("Já existe um grupo com esse nome", true);
  groups.push(name);
  input.value = "";
  persistState(); renderGroups();
  toast("Grupo " + name + " criado");
};
document.getElementById("refreshAvatars").onclick = async () => {
  if (!isTauri) return toast("Avatar real só no app instalado");
  if (!accounts.length) return toast("Nenhuma conta pra atualizar");
  const btn = document.getElementById("refreshAvatars");
  btn.disabled = true;
  toast("Buscando avatares…");
  let ok = 0;
  for (const a of accounts) {
    if (await refreshAvatar(a, true)) ok++;
    await new Promise((r) => setTimeout(r, 450));
  }
  btn.disabled = false;
  render();
  toast(`Avatares atualizados: ${ok}/${accounts.length}`, ok === 0);
};
document.getElementById("closeRoblox").onclick = async () => {
  if (!isTauri) return toast("Protótipo: aqui fecharia o cliente oficial");
  if (!confirm("Fechar o Roblox aberto neste PC?")) return;
  try {
    const n = await invoke("close_roblox");
    toast(n ? `Roblox fechado (${n} processo${n > 1 ? "s" : ""})` : "Nenhum Roblox aberto neste PC");
  } catch (e) { toast("Não consegui fechar: " + errText(e), true); }
};
document.getElementById("searchGame").onclick = searchGame;
document.getElementById("refreshTrending").onclick = loadTrending;
document.getElementById("placeSearch").addEventListener("keydown", (e) => {
  if (e.key === "Enter") searchGame();
});
document.getElementById("refreshPlaying").onclick = async () => {
  if (!isTauri) return toast("Jogadores reais só no app instalado");
  const saved = games.filter((g) => g.universeId);
  if (!saved.length) return toast("Nenhum jogo salvo com dados pra atualizar");
  const btn = document.getElementById("refreshPlaying");
  btn.disabled = true;
  btn.textContent = "Atualizando…";
  try {
    const updates = await invoke("refresh_games_playing",
      { universeIds: saved.map((g) => g.universeId) });
    let changed = 0;
    for (const u of updates) {
      const g = games.find((x) => x.universeId === u.universe_id);
      if (g && g.playing !== u.playing) { g.playing = u.playing; changed++; }
    }
    persistState();
    renderGames();
    toast("Jogadores online atualizados em " + updates.length + " jogo(s)");
  } catch (e) {
    toast("Não consegui atualizar: " + errText(e), true);
  } finally {
    btn.disabled = false;
    btn.textContent = "⟳ Atualizar jogadores";
  }
};
for (const id of ["serverSort", "serverMaxPing", "serverMinPlayers", "serverMaxPlayers"]) {
  document.getElementById(id).addEventListener("input", renderGames);
  document.getElementById(id).addEventListener("change", renderGames);
}
document.getElementById("joinVip").onclick = async () => {
  const link = document.getElementById("vipLink").value.trim();
  if (!link) return toast("Cola o link VIP primeiro", true);
  if (!isTauri) return toast("Join VIP real só no app instalado");
  try {
    await invoke("join_vip_link", { link });
    document.getElementById("vipLink").value = "";
    toast("Abrindo servidor privado no Roblox oficial…");
  } catch (e) { toast(errText(e), true); }
};
document.getElementById("officialSettings").onclick = async () => {
  if (!isTauri) return toast("Protótipo: abriria as configurações oficiais");
  try { await invoke("open_link", { url: "https://www.roblox.com/my/account" }); }
  catch (e) { toast("Não consegui abrir: " + errText(e), true); }
};

// Apagar todos os dados locais (exclusão LGPD), com confirmação.
document.getElementById("wipeData").onclick = async () => {
  if (!confirm("Apagar TODOS os dados locais (contas, grupos, jogos e preferências)? Não tem desfazer (não apaga conta do Roblox).")) return;
  if (!confirm("Tem certeza? Exporta um backup antes se quiser guardar os dados.")) return;
  try {
    if (isTauri) await invoke("wipe_local_data");
    else { localStorage.removeItem("organizador-contas"); localStorage.removeItem("organizador-estado"); }
    accounts = []; games = []; groups = [...DEFAULT_GROUPS];
    lastAccount = null; profileDirs = {}; profileInfo = {};
    for (const k of Object.keys(favoritesCache)) delete favoritesCache[k];
    settings = { accent: "#e8d5ae", showStats: true, pollSecs: 2, ramAlertGb: 3, closeToTray: true, browser: "auto", compact: false, windowWidth: null, windowHeight: null, windowX: null, windowY: null, windowMaximized: false };
    applySettings(); render(true); renderGroups(); renderGames();
    toast("Dados locais apagados");
  } catch (e) { toast("Não consegui apagar: " + errText(e), true); }
};

// ------------------------------------------------------------------
// Backup criptografado
// ------------------------------------------------------------------
let passwordResolve = null;
function askPassword(title, hint, withConfirm) {
  document.getElementById("passwordTitle").textContent = title;
  document.getElementById("passwordHint").textContent = hint;
  document.getElementById("passwordConfirmRow").hidden = !withConfirm;
  document.getElementById("passwordInput").value = "";
  document.getElementById("passwordConfirm").value = "";
  const modal = document.getElementById("passwordModal");
  modal.showModal();
  document.getElementById("passwordInput").focus();
  return new Promise((resolve) => {
    passwordResolve = (value) => {
      document.getElementById("passwordInput").value = "";
      document.getElementById("passwordConfirm").value = "";
      modal.close();
      resolve(value);
    };
  });
}
document.getElementById("passwordOk").onclick = () => {
  const pw = document.getElementById("passwordInput").value;
  const confirmRow = !document.getElementById("passwordConfirmRow").hidden;
  if (pw.length < 8) return toast("Senha precisa de pelo menos 8 caracteres", true);
  if (confirmRow && pw !== document.getElementById("passwordConfirm").value)
    return toast("As senhas não conferem", true);
  passwordResolve?.(pw);
};
document.getElementById("passwordModal").addEventListener("close", () => {
  passwordResolve?.(null);
  passwordResolve = null;
});
document.getElementById("exportBackup").onclick = async () => {
  if (!isTauri) return toast("Backup criptografado só no app instalado");
  if (!accounts.length) return toast("Nenhuma conta pra exportar", true);
  const pw = await askPassword("Exportar backup completo",
    "Contas, grupos, jogos, preferências e histórico local — nunca perfis de navegador nem sessões. Escolhe uma senha pro arquivo: sem ela ninguém abre o backup, e ela não fica salva em lugar nenhum.", true);
  if (!pw) return;
  try {
    const content = await invoke("export_backup", {
      password: pw, accounts: accounts.map(toBackend), state: stateToBackend(),
    });
    const blob = new Blob([content], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = "roblox-accounts-backup.json";
    link.click();
    URL.revokeObjectURL(url);
    toast("Backup exportado ✓");
  } catch (e) { toast("Falha no backup: " + errText(e), true); }
};
document.getElementById("importBackup").onclick = () => {
  if (!isTauri) return toast("Backup criptografado só no app instalado");
  document.getElementById("backupFile").click();
};
document.getElementById("backupFile").onchange = async (ev) => {
  const file = ev.target.files[0];
  ev.target.value = "";
  if (!file) return;
  if (file.size > 5 * 1024 * 1024) return toast("Arquivo grande demais pra um backup", true);
  const content = await file.text();
  const pw = await askPassword("Importar backup", "Senha que foi usada ao exportar esse arquivo.", false);
  if (!pw) return;
  try {
    const imported = await invoke("import_backup", { password: pw, content });
    const importedAccounts = imported.accounts || [];
    const hasState = !!imported.state;
    if (!confirm(`O backup tem ${importedAccounts.length} conta(s)` +
        (hasState ? " e as preferências/grupos/jogos salvos" : " (backup antigo, só contas)") +
        `. Substituir as ${accounts.length} atuais? Perfis/sessões não vêm no backup.`)) return;
    accounts = importedAccounts.map(fromBackend);
    if (hasState) stateFromBackend(imported.state);
    for (const a of accounts) if (!groups.includes(a.group)) groups.push(a.group);
    if (lastAccount && !accounts.some((a) => a.name === lastAccount)) lastAccount = null;
    profileDirs = {}; profileInfo = {};
    applySettings();
    await persist(); persistState();
    render(); renderGroups(); renderGames(); refreshProfileDirs();
    toast("Backup importado ✓ — loga de novo em cada perfil quando for jogar");
  } catch (e) { toast("Não consegui importar: " + errText(e), true); }
};

// ------------------------------------------------------------------
// Navegação, settings, atalhos
// ------------------------------------------------------------------
function applySettings() {
  document.documentElement.dataset.accent = settings.accent;
  document.body.classList.toggle("compact", !!settings.compact);
  for (const btn of document.querySelectorAll("[data-accent]")) {
    const selected = btn.dataset.accent === settings.accent;
    btn.setAttribute("aria-pressed", String(selected));
  }
  for (const btn of document.querySelectorAll("[data-setting]")) {
    const on = !!settings[btn.dataset.setting];
    btn.classList.toggle("on", on);
    btn.setAttribute("aria-checked", String(on));
  }
  const ram = document.getElementById("ramAlert");
  ram.value = settings.ramAlertGb;
  document.getElementById("ramAlertVal").textContent = settings.ramAlertGb + " GB";
  const poll = document.getElementById("pollSecs");
  poll.value = settings.pollSecs;
  document.getElementById("pollSecsVal").textContent = settings.pollSecs + "s";
  document.getElementById("browserChoice").value = settings.browser;
}
document.getElementById("search").oninput = () => render();
document.getElementById("placeSearch").addEventListener("input", renderGames);
document.getElementById("groupFilter").onchange = () => { renderFilterChips(); render(); };
document.getElementById("sortBy").onchange = () => render();
document.querySelectorAll("#nav button").forEach((b) => {
  b.onclick = () => {
    document.querySelectorAll("#nav button").forEach((x) => {
      x.classList.remove("active");
      x.removeAttribute("aria-current");
    });
    b.classList.add("active");
    b.setAttribute("aria-current", "page");
    ["accounts", "groups", "games", "options"].forEach((v) => {
      const section = document.getElementById("view-" + v);
      const show = b.dataset.view === v;
      section.classList.toggle("hidden", !show);
      if (show && v === "games" && !trendingLoaded) loadTrending();
      if (show) {
        section.classList.remove("view-enter");
        void section.offsetWidth;
        section.classList.add("view-enter");
      }
    });
  };
});
document.getElementById("ramAlert").oninput = (e) => {
  settings.ramAlertGb = Number(e.target.value);
  document.getElementById("ramAlertVal").textContent = e.target.value + " GB";
  persistState();
};
document.getElementById("browserChoice").onchange = (e) => {
  settings.browser = e.target.value;
  persistState();
  profileDirs = {};
  refreshProfileDirs();
  toast("Navegador dos perfis salvo: " +
    ({ auto: "Automático", edge: "Microsoft Edge", chrome: "Google Chrome" })[settings.browser]);
};
document.getElementById("pollSecs").oninput = (e) => {
  settings.pollSecs = Number(e.target.value);
  document.getElementById("pollSecsVal").textContent = e.target.value + "s";
  persistState();
};
document.getElementById("openShortcuts").onclick = () => openModal("shortcutsModal");
document.getElementById("openShortcutsOpt").onclick = () => openModal("shortcutsModal");
document.addEventListener("keydown", (e) => {
  const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName || "");
  if (e.key === "?" && !typing && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    openModal("shortcutsModal");
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    document.querySelector('[data-view="accounts"]').click();
    document.getElementById("search").focus();
    document.getElementById("search").select();
  }
  if (e.key === "Escape") {
    for (const d of document.querySelectorAll("dialog[open]")) d.close();
  }
});

// ------------------------------------------------------------------
// Boot + monitoramento (alertas de RAM e de fechamento)
// ------------------------------------------------------------------
let wasRunning = false;
let ramAlerted = false;
async function pollOnce() {
  try {
    const stats = await invoke("roblox_process_stats");
    const target = accounts.find((a) => (a.papel || "").includes("este PC"));
    const running = stats.length > 0;
    let changed = running !== wasRunning;
    for (const a of accounts) {
      if (a === target && running) {
        const ram = stats[0].memory_bytes / 1e9;
        const cpu = stats[0].cpu_percent;
        if (!a.running || Math.abs((a.ram ?? 0) - ram) > 0.05 ||
            Math.abs((a.cpu ?? 0) - cpu) > 0.5) changed = true;
        a.running = true; a.ram = ram; a.cpu = cpu;
        if (ram > settings.ramAlertGb && !ramAlerted) {
          ramAlerted = true;
          toast(`Roblox usando ${ram.toFixed(1)} GB de RAM (acima do limite de ${settings.ramAlertGb} GB)`, true);
        }
        if (ram < settings.ramAlertGb * 0.9) ramAlerted = false;
      } else if (a.running) {
        a.running = false;
        changed = true;
      }
    }
    if (wasRunning && !running) {
      toast("O Roblox fechou neste PC", true);
      ramAlerted = false;
    }
    wasRunning = running;
    // Só re-renderiza se algo visível mudou (performance do poll).
    if (changed && !document.getElementById("view-accounts").classList.contains("hidden"))
      render();
  } catch { /* monitoramento indisponível neste ciclo */ }
}
async function boot() {
  if (isTauri) {
    try { stateFromBackend(await invoke("load_state")); }
    catch (e) { toast("Não consegui carregar as preferências: " + errText(e), true); }
    try { accounts = (await invoke("load_accounts")).map(fromBackend); }
    catch (e) { toast("Não consegui carregar as contas salvas: " + errText(e), true); }
    for (const a of accounts) if (!groups.includes(a.group)) groups.push(a.group);
    applySettings();
    render(true); renderGroups(); renderGames(); renderFilterChips();
    refreshProfileDirs();
    const loop = async () => {
      await pollOnce();
      setTimeout(loop, settings.pollSecs * 1000);
    };
    loop();
  } else {
    try {
      const saved = JSON.parse(localStorage.getItem("organizador-contas") || "null");
      if (Array.isArray(saved) && saved.length) accounts = saved;
      const st = JSON.parse(localStorage.getItem("organizador-estado") || "null");
      if (st) stateFromBackend(st);
    } catch {}
    applySettings();
    render(true); renderGroups(); renderGames(); renderFilterChips();
    setInterval(() => {
      const a = accounts.find((x) => x.running);
      if (!a) return;
      a.ram = Math.max(1.6, Math.min(2.8, (a.ram ?? 2.2) + (Math.random() - 0.5) * 0.12));
      a.cpu = Math.max(3, Math.min(16, (a.cpu ?? 8) + (Math.random() - 0.5) * 2.4));
      if (!document.getElementById("view-accounts").classList.contains("hidden")) render();
    }, 2000);
  }
}
boot();
