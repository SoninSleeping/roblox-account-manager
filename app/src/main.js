// Frontend do organizador (v0.3.0).
// Blueprint de segurança: renderização só com createElement/
// textContent/setAttribute — nenhuma inserção de HTML com dados dinâmicos.
// No app Tauri, tudo que é dado/cripto/rede passa pelos comandos Rust.
// No navegador (protótipo), cai pra localStorage com contas fictícias.
import { invoke } from "@tauri-apps/api/core";

const isTauri = "__TAURI_INTERNALS__" in window;
const colors = ["#e8d5ae", "#c9a86a", "#a8c3a0", "#9db4c8", "#c8a2a2", "#b7a6d9"];

// Conta no frontend:
// {name, displayName, id, avatarUrl, group, papel, fav, lastUsed,
//  running, ram, cpu}
let accounts = isTauri
  ? []
  : [
      { name: "conta_principal", id: "000000001", group: "Principal", running: true, ram: 2.2, cpu: 8.6, papel: "Jogando · este PC", lastUsed: new Date().toISOString() },
      { name: "alt_de_teste", id: "000000002", group: "Alt", running: false, papel: "AFK · celular", lastUsed: daysAgo(3) },
      { name: "storage_itens", id: "000000003", group: "Storage", running: false, papel: "Storage", lastUsed: daysAgo(24) },
      { name: "segunda_conta", id: "000000004", group: "Alt", running: false, papel: "Reserva", lastUsed: daysAgo(9) },
    ];

const grid = document.getElementById("grid");
let toastTimer = null;

function daysAgo(n) {
  return new Date(Date.now() - n * 86400000).toISOString();
}
function toast(msg, isError = false) {
  const t = document.getElementById("toast");
  // Pico-fim: sucesso termina com confirmação visual clara.
  t.textContent = isError || msg.includes("✓") ? msg : "✓ " + msg;
  t.classList.toggle("error", isError);
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove("show"), isError ? 5200 : 2800);
}
function errText(e) {
  return typeof e === "string" ? e : e?.message || String(e);
}
function validAvatar(url) {
  return typeof url === "string" && /^https:\/\/([a-z0-9-]+\.)*rbxcdn\.com\//i.test(url);
}
function lastUsedDays(a) {
  if (!a.lastUsed) return null;
  const d = Math.floor((Date.now() - new Date(a.lastUsed).getTime()) / 86400000);
  return Number.isFinite(d) ? Math.max(0, d) : null;
}

// ------------------------------------------------------------------
// Persistência
// ------------------------------------------------------------------
function toBackend(a) {
  return {
    username: a.name,
    display_name: a.displayName ?? null,
    user_id: /^\d+$/.test(a.id ?? "") ? Number(a.id) : null,
    group: a.group,
    favorite: !!a.fav,
    last_used: a.lastUsed ?? null,
    notes: a.notes ?? null,
    role: a.papel ?? null,
    device: a.device ?? null,
    avatar_url: a.avatarUrl ?? null,
  };
}
function fromBackend(a) {
  return {
    name: a.username,
    displayName: a.display_name ?? null,
    id: a.user_id != null ? String(a.user_id) : "—",
    avatarUrl: a.avatar_url ?? null,
    group: a.group,
    fav: !!a.favorite,
    lastUsed: a.last_used ?? null,
    notes: a.notes ?? null,
    papel: a.role ?? "",
    device: a.device ?? null,
    running: false,
  };
}
async function persist() {
  if (isTauri) {
    try {
      await invoke("save_accounts", { accounts: accounts.map(toBackend) });
    } catch (e) {
      toast("Não consegui salvar as contas: " + errText(e), true);
    }
  } else {
    try {
      localStorage.setItem(
        "organizador-contas",
        JSON.stringify(accounts.map(({ running, ram, cpu, ...rest }) => rest))
      );
    } catch {}
  }
}

// ------------------------------------------------------------------
// Render
// ------------------------------------------------------------------
// Helpers de DOM (blueprint: nunca inserir HTML com dados dinâmicos).
function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}
function actionButton(className, label, action, name, title) {
  const btn = el("button", className, label);
  btn.dataset.action = action;
  btn.dataset.name = name;
  if (title) btn.title = title;
  return btn;
}
function avatarEl(a, i) {
  const box = el("div", "avatar");
  const initial = (a.name[0] || "?").toUpperCase();
  if (validAvatar(a.avatarUrl)) {
    box.classList.add("loading"); // skeleton enquanto a skin carrega
    const img = document.createElement("img");
    img.addEventListener("load", () => box.classList.remove("loading"));
    img.setAttribute("src", a.avatarUrl);
    img.setAttribute("alt", "Avatar de " + a.name);
    img.addEventListener("error", () => {
      box.classList.remove("loading");
      img.remove();
      box.style.background = colors[0];
      box.prepend(document.createTextNode(initial));
    });
    box.appendChild(img);
  } else {
    box.style.background = colors[i % colors.length];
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
  let list = accounts.filter(
    (a) => a.name.toLowerCase().includes(q) && (!g || a.group === g)
  );
  const sort = document.getElementById("sortBy").value;
  if (sort === "name") list = [...list].sort((x, y) => x.name.localeCompare(y.name));
  if (sort === "recent")
    list = [...list].sort((x, y) => (lastUsedDays(x) ?? 999) - (lastUsedDays(y) ?? 999));
  document.getElementById("count").textContent =
    accounts.length + " contas salvas" + (isTauri ? "" : " (fictícias, só protótipo)");
  const cards = list.map((a, i) => {
    const days = lastUsedDays(a);
    const lastTxt =
      days === null ? "sem uso registrado"
      : days === 0 ? "usada hoje"
      : "último uso há " + days + "d" + (days >= 20 ? " ●" : "");
    // Von Restorff: rodando/favorita se destaca das demais.
    const card = el(
      "article",
      "card" + (a.running ? " is-running" : "") + (a.fav ? " is-fav" : "") +
        (animate ? " enter" : "")
    );
    if (animate) card.style.setProperty("--i", Math.min(i, 12)); // stagger
    card.appendChild(avatarEl(a, i));
    card.appendChild(el("h3", null, a.displayName || a.name));
    card.appendChild(el("p", null, "@" + a.name + " · ID " + a.id));
    card.appendChild(el("span", "tag", a.group + (a.running ? " · rodando" : "")));
    card.appendChild(el("p", null, a.papel || ""));
    card.appendChild(el("p", null, lastTxt));
    const stats = el("div", "stats");
    if (a.running) {
      const ram = el("span", "chip");
      ram.append("▦ ", el("b", null, (a.ram ?? 0).toFixed(1) + " GB"));
      const cpu = el("span", "chip");
      cpu.append("◉ ", el("b", null, (a.cpu ?? 0).toFixed(1) + "%"), " CPU");
      stats.append(ram, cpu);
    } else {
      stats.appendChild(el("span", "chip", "fechado"));
    }
    card.appendChild(stats);
    const row = el("div", "row");
    row.append(
      actionButton("icon", "⟳", "refresh", a.name, "Atualizar avatar/skin"),
      actionButton("icon", a.fav ? "★" : "☆", "fav", a.name, "Favoritar"),
      actionButton("icon", "🗑", "remove", a.name, "Remover")
    );
    card.appendChild(row);
    card.appendChild(actionButton("launch", "▶ Abrir Roblox", "launch", a.name));
    return card;
  });
  const add = actionButton("add", null, "add", "");
  add.append(el("b", null, "＋"), document.createTextNode("Add account"));
  grid.replaceChildren(...cards, add);
}
function renderGroups() {
  const groups = [...new Set(accounts.map((a) => a.group))];
  const cards = groups.map((g, i) => {
    const card = el("article", "card");
    const box = el("div", "avatar", (g[0] || "?").toUpperCase());
    box.style.background = colors[i % colors.length];
    card.appendChild(box);
    card.appendChild(el("h3", null, g));
    card.appendChild(el("p", null, accounts.filter((a) => a.group === g).length + " conta(s)"));
    card.appendChild(actionButton("launch", "Ver contas", "filter-group", g));
    return card;
  });
  document.getElementById("groupGrid").replaceChildren(...cards);
}
const games = [
  { name: "Jogo favorito (exemplo)", placeId: "0000000001", kind: "★ favorito" },
  { name: "Jogo recente (exemplo)", placeId: "0000000002", kind: "recente" },
];
const servers = [
  { id: "srv-a1", players: 3, max: 12, ping: 41 },
  { id: "srv-b2", players: 7, max: 12, ping: 58 },
  { id: "srv-c3", players: 11, max: 12, ping: 73 },
];
function optRow(title, sub, btnLabel, btnName) {
  const row = el("div", "opt");
  const txt = el("div", "txt");
  txt.append(el("b", null, title), el("small", null, sub));
  row.append(txt, actionButton("icon game-enter", btnLabel, "soon", btnName));
  return row;
}
function renderGames() {
  document.getElementById("gameList").replaceChildren(
    ...games.map((g) => optRow(g.name, g.kind + " · PlaceId " + g.placeId, "▶ Entrar", "abriria o Roblox oficial neste jogo"))
  );
  document.getElementById("serverList").replaceChildren(
    ...[...servers]
      .sort((a, b) => a.players - b.players)
      .map((sv) => optRow(sv.id, sv.players + "/" + sv.max + " jogadores · ping " + sv.ping + " ms", "▶ Entrar", "entraria neste servidor pelo link oficial"))
  );
}

// ------------------------------------------------------------------
// Ações
// ------------------------------------------------------------------
async function resolveInto(a) {
  const r = await invoke("resolve_account", { username: a.name });
  a.name = r.username;
  a.displayName = r.display_name ?? a.displayName ?? null;
  a.id = String(r.user_id);
  if (r.avatar_url) a.avatarUrl = r.avatar_url;
  return r;
}
const refreshing = new Set();
async function refreshAvatar(a, silent = false) {
  if (!isTauri) return toast("Avatar real só no app instalado");
  if (refreshing.has(a.name)) return false;
  refreshing.add(a.name);
  try {
    await resolveInto(a);
    await persist();
    render();
    if (!silent) toast("Avatar de " + a.name + " atualizado");
    return true;
  } catch (e) {
    if (!silent) toast("Não consegui buscar o avatar: " + errText(e), true);
    return false;
  } finally {
    refreshing.delete(a.name);
  }
}
async function launch(a) {
  a.lastUsed = new Date().toISOString();
  if (isTauri) {
    try {
      await invoke("open_roblox", { placeId: null });
      toast("Abrindo o Roblox oficial… (conta logada é a da sessão do PC)");
    } catch (e) {
      toast("Não consegui abrir o Roblox: " + errText(e), true);
    }
  } else {
    toast("Protótipo: abriria o Roblox oficial para " + a.name);
  }
  await persist();
  render();
}
document.addEventListener("click", async (ev) => {
  const btn = ev.target.closest("[data-action]");
  if (btn) {
    const { action, name } = btn.dataset;
    const a = accounts.find((x) => x.name === name);
    if (action === "add") openModal("modal", ev);
    else if (action === "soon") toast("Em breve: " + name);
    else if (action === "filter-group") {
      document.getElementById("groupFilter").value = name;
      document.querySelector('[data-view="accounts"]').click();
      render();
    } else if (a && action === "fav") {
      a.fav = !a.fav;
      await persist();
      render();
    } else if (a && action === "remove") {
      if (!confirm(`Remover ${a.name} do organizador? (não apaga a conta do Roblox)`)) return;
      accounts = accounts.filter((x) => x.name !== name);
      await persist();
      render();
      renderGroups();
      toast(name + " removida");
    } else if (a && action === "refresh") {
      btn.textContent = "…";
      await refreshAvatar(a);
    } else if (a && action === "launch") {
      await launch(a);
    }
    return;
  }
  const closeBtn = ev.target.closest("[data-close]");
  if (closeBtn) document.getElementById(closeBtn.dataset.close).close();
  const soon = ev.target.closest("[data-soon]");
  if (soon) toast("Em breve: " + soon.dataset.soon);
  const accent = ev.target.closest("[data-accent]");
  if (accent) {
    document.documentElement.style.setProperty("--accent", accent.dataset.accent);
    toast("Tema atualizado");
  }
  const pref = ev.target.closest("[data-pref]");
  if (pref) {
    pref.classList.toggle("on");
    toast("Preferência salva");
  }
});
document.getElementById("refreshAvatars").onclick = async () => {
  if (!isTauri) return toast("Avatar real só no app instalado");
  if (!accounts.length) return toast("Nenhuma conta pra atualizar");
  const btn = document.getElementById("refreshAvatars");
  btn.disabled = true;
  toast("Buscando avatares…");
  let ok = 0;
  // Sequencial com pausa: não martelar a API pública (evita HTTP 429).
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
  } catch (e) {
    toast("Não consegui fechar: " + errText(e), true);
  }
};
document.getElementById("confirmAdd").onclick = async (ev) => {
  const name = document.getElementById("newUser").value.trim();
  if (!name) return toast("Digita um username primeiro", true);
  if (accounts.some((a) => a.name.toLowerCase() === name.toLowerCase()))
    return toast("Essa conta já está na lista", true);
  const a = {
    name,
    id: "—",
    group: document.getElementById("newGroup").value,
    papel: document.getElementById("newRole").value,
    running: false,
    lastUsed: null,
  };
  ev.target.disabled = true;
  if (isTauri) {
    try {
      await resolveInto(a);
    } catch (e) {
      toast("Adicionei sem avatar: " + errText(e), true);
    }
  }
  ev.target.disabled = false;
  accounts.push(a);
  await persist();
  document.getElementById("newUser").value = "";
  document.getElementById("modal").close();
  render();
  renderGroups();
  toast(a.name + " adicionada" + (a.avatarUrl ? " com avatar ✓" : ""));
};

function openModal(id, ev) {
  const modal = document.getElementById(id);
  if (ev?.clientX) {
    // Origem do toque: cresce a partir de onde o usuário clicou.
    modal.style.transformOrigin =
      ev.clientX - window.innerWidth / 2 + window.innerWidth / 2 + "px " +
      (ev.clientY - window.innerHeight / 2 + window.innerHeight / 2) + "px";
  }
  modal.classList.remove("pop");
  void modal.offsetWidth; // reinicia a animação
  modal.classList.add("pop");
  modal.showModal();
}

// Apagar todos os dados locais (exclusão LGPD), com confirmação.
document.getElementById("wipeData").onclick = async () => {
  if (!confirm("Apagar TODAS as contas salvas neste PC? Não tem desfazer (não apaga conta do Roblox)."))
    return;
  if (!confirm("Tem certeza? Exporta um backup antes se quiser guardar os dados."))
    return;
  try {
    if (isTauri) await invoke("wipe_local_data");
    else localStorage.removeItem("organizador-contas");
    accounts = [];
    render(true);
    renderGroups();
    toast("Dados locais apagados");
  } catch (e) {
    toast("Não consegui apagar: " + errText(e), true);
  }
};

// ------------------------------------------------------------------
// Backup criptografado
// ------------------------------------------------------------------
let passwordResolve = null;
function askPassword(title, hint, withConfirm) {
  document.getElementById("passwordTitle").textContent = title;
  document.getElementById("passwordHint").textContent = hint;
  document.getElementById("passwordConfirmRow").style.display = withConfirm ? "" : "none";
  document.getElementById("passwordInput").value = "";
  document.getElementById("passwordConfirm").value = "";
  const modal = document.getElementById("passwordModal");
  modal.showModal();
  document.getElementById("passwordInput").focus();
  return new Promise((resolve) => {
    passwordResolve = (value) => {
      // Não deixar a senha parada no DOM depois do uso.
      document.getElementById("passwordInput").value = "";
      document.getElementById("passwordConfirm").value = "";
      modal.close();
      resolve(value);
    };
  });
}
document.getElementById("passwordOk").onclick = () => {
  const pw = document.getElementById("passwordInput").value;
  const confirmRow = document.getElementById("passwordConfirmRow").style.display !== "none";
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
  const pw = await askPassword(
    "Exportar backup",
    "Escolhe uma senha pro arquivo. Sem ela ninguém abre o backup — e ela não fica salva em lugar nenhum.",
    true
  );
  if (!pw) return;
  try {
    const content = await invoke("export_backup", {
      password: pw,
      accounts: accounts.map(toBackend),
    });
    const blob = new Blob([content], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = "roblox-accounts-backup.json";
    link.click();
    URL.revokeObjectURL(url);
    toast("Backup exportado ✓");
  } catch (e) {
    toast("Falha no backup: " + errText(e), true);
  }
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
    if (!confirm(`O backup tem ${imported.length} conta(s). Substituir as ${accounts.length} atuais?`))
      return;
    accounts = imported.map(fromBackend);
    await persist();
    render();
    renderGroups();
    toast("Backup importado ✓");
  } catch (e) {
    toast("Não consegui importar: " + errText(e), true);
  }
};

// ------------------------------------------------------------------
// Navegação, busca, sliders
// ------------------------------------------------------------------
document.getElementById("search").oninput = () => render(true);
document.getElementById("groupFilter").onchange = () => render(true);
document.getElementById("sortBy").onchange = () => render(true);
document.querySelectorAll("#nav button").forEach((b) => {
  b.onclick = () => {
    document.querySelectorAll("#nav button").forEach((x) => x.classList.remove("active"));
    b.classList.add("active");
    ["accounts", "groups", "games", "options"].forEach((v) => {
      const section = document.getElementById("view-" + v);
      const show = b.dataset.view === v;
      section.classList.toggle("hidden", !show);
      if (show) {
        section.classList.remove("view-enter");
        void section.offsetWidth;
        section.classList.add("view-enter");
      }
    });
  };
});
document.getElementById("ramAlert").oninput = (e) => {
  document.getElementById("ramAlertVal").textContent = e.target.value + " GB";
};
document.getElementById("volume").oninput = (e) => {
  document.getElementById("volumeVal").textContent = e.target.value;
};

// ------------------------------------------------------------------
// Boot + monitoramento
// ------------------------------------------------------------------
async function boot() {
  if (isTauri) {
    try {
      const saved = await invoke("load_accounts");
      accounts = saved.map(fromBackend);
    } catch (e) {
      toast("Não consegui carregar as contas salvas: " + errText(e), true);
    }
    const poll = async () => {
      try {
        const stats = await invoke("roblox_process_stats");
        // O card "rodando" é o da conta com papel neste PC.
        const target = accounts.find((a) => (a.papel || "").includes("este PC"));
        for (const a of accounts) {
          if (a === target && stats.length) {
            a.running = true;
            a.ram = stats[0].memory_bytes / 1e9;
            a.cpu = stats[0].cpu_percent;
          } else {
            a.running = false;
          }
        }
        render();
      } catch (e) {
        /* monitoramento indisponível neste ciclo */
      }
    };
    poll();
    setInterval(poll, 2000);
  } else {
    try {
      const saved = JSON.parse(localStorage.getItem("organizador-contas") || "null");
      if (Array.isArray(saved) && saved.length) accounts = saved;
    } catch {}
    // Simulação de RAM/CPU só no protótipo do navegador.
    setInterval(() => {
      const a = accounts.find((x) => x.running);
      if (!a) return;
      a.ram = Math.max(1.6, Math.min(2.8, (a.ram ?? 2.2) + (Math.random() - 0.5) * 0.12));
      a.cpu = Math.max(3, Math.min(16, (a.cpu ?? 8) + (Math.random() - 0.5) * 2.4));
      render();
    }, 2000);
  }
  render(true);
  renderGroups();
  renderGames();
}
boot();
