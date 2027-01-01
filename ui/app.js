const $ = (s) => document.querySelector(s),
  main = $("main"),
  dialog = $("dialog"),
  api = (op, data = null) => window.__TAURI__.core.invoke("api", { op, data }),
  esc = (x) =>
    String(x ?? "").replace(
      /[&<>"']/g,
      (k) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        })[k],
    ),
  T = (cn, en) => (S.lang === "en" ? en : cn);
let S = {},
  statusInfo = {},
  page = 0,
  draft,
  drag,
  toastTimer,
  dirty = false,
  tests = {},
  busy = false;
const P = () => S.providers,
  A = () => P().find((p) => p.id === S.active),
  btn = (op, label, cls = "", i = "") =>
    `<button data-op="${op}" data-i="${i}" class="${cls}">${label}</button>`,
  field = (k, label, v = "", type = "text", extra = "") =>
    `<label ${extra}>${label}<input data-k="${k}" type="${type}" value="${esc(v)}" ${type === "number" ? 'min="0" step="any"' : ""}></label>`,
  sel = (k, label, v, opts) =>
    `<label>${label}<select data-k="${k}">${opts.map(([id, name]) => `<option value="${esc(id)}" ${v === id ? "selected" : ""}>${esc(name)}</option>`).join("")}</select></label>`,
  sw = (k, l) =>
    `<label class="sw">${l}<input data-k="${k}" type="checkbox" ${S[k] ? "checked" : ""}></label>`,
  icon = (i) =>
    `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="${["M4 4h16v6H4z M4 14h16v6H4z M7 7h1 M7 17h1", "M12 2 2 7l10 5 10-5z M2 12l10 5 10-5 M2 17l10 5 10-5", "M4 20V10 M12 20V4 M20 20v-7", "M5 4h14v16H5z M9 9h6 M9 13h6 M9 17h3", "M3 7h5m4 0h9M3 17h10m4 0h4M8 5h4v4H8zM13 15h4v4h-4z", "M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11Z"][i]}"/></svg>`;
function notify(msg) {
  if (dialog.open) {
    $("#msg").textContent = msg;
    return;
  }
  let t = $("#toast");
  t.textContent = msg;
  t.style.display = "block";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.style.display = "none"), 4200);
}
window.addEventListener("unhandledrejection", (e) => notify(String(e.reason)));
window.addEventListener("error", (e) => notify(e.message));
function theme() {
  document.documentElement.classList.toggle(
    "dark",
    S.theme === "dark" ||
      (S.theme === "auto" && matchMedia("(prefers-color-scheme:dark)").matches),
  );
}
matchMedia("(prefers-color-scheme:dark)").onchange = theme;
let restarting = false;
async function launchDesktop() {
  if (restarting) return;
  restarting = true;
  const button = document.querySelector('[data-op="restart"]');
  if (button) button.disabled = true;
  try {
    notify(
      T(
        "正在关闭旧进程并检查托盘，请稍候…",
        "Closing desktop processes and checking for remaining instances…",
      ),
    );
    await api("codex");
    notify(T("ChatGPT 已重新启动", "ChatGPT launched"));
  } catch (e) {
    alert(String(e));
  } finally {
    restarting = false;
    if (button) button.disabled = false;
  }
}
async function restart(updated = true) {
  if (restarting) return;
  const prefix = updated
    ? T("Codex 配置已更新。\n", "Codex configuration updated.\n")
    : "";
  if (
    confirm(
      prefix +
        T(
          "现在启动或重启 ChatGPT（Codex）？请先保存工作。若正常退出失败，将分轮强制关闭残留的桌面端及其 Codex 子进程，正在执行的任务会中断。",
          "Launch or restart ChatGPT (Codex)? Save your work first. Remaining desktop processes and their Codex helpers will be forcibly closed if normal exit fails. Active tasks will be interrupted.",
        ),
    )
  )
    await launchDesktop();
}
async function save(op = "save", next = S) {
  let changed;
  try {
    changed = await api(op, next);
  } catch (e) {
    S = await api("get");
    if (!dialog.open) render();
    throw e;
  }
  dialog.close();
  draft = null;
  dirty = false;
  S = await api("get");
  await poll();
  render();
  notify(T("已保存", "Saved"));
  if (changed) await restart();
}
async function poll() {
  statusInfo = await api("status");
  let { link, port, notice } = statusInfo;
  if (
    !ownsLogin &&
    (!accountBusy || ["login", "stopping"].includes(accountBusy)) &&
    accountBusy !== statusInfo.loginState
  ) {
    accountBusy = statusInfo.loginState || "";
    if (page === 5) {
      lunaPage($("section"));
      if (!accountBusy) loadAccount();
    }
  }
  $("footer").innerHTML =
    `<span class="${port ? "ok" : "danger"}">● ${port ? T("网关运行中", "Online") : T("端口不可用", "Port unavailable")}</span><span class="mono">127.0.0.1:${port || S.port}</span><span>v2.0.1</span>`;
  if (notice && !dialog.open) {
    S = await api("get");
    render();
    if (notice === "restart") await restart();
    else if (notice !== "reload") notify(notice);
  }
  if (
    $(".link") &&
    $(".link").dataset.snapshot !== JSON.stringify(statusInfo)
  ) {
    $(".link").innerHTML = linkUI();
    $(".link").dataset.snapshot = JSON.stringify(statusInfo);
  }
}
function linkUI() {
  let linked = statusInfo.link === "on",
    warn = statusInfo.link === "changed";
  let image = A()?.imageModel;
  const nativeMode = A()?.imageMode !== "mcp";
  let label = image
    ? `<small class="${linked && (nativeMode || statusInfo.images) ? "ok" : ""}">${esc(image)} · ${linked && (nativeMode || statusInfo.images) ? (nativeMode ? T("原生图片", "Native images") : T("MCP 已注册", "MCP registered")) : T("待接管或检查配置", "Check connection")}</small>`
    : "";
  const r = statusInfo.route || {};
  const route = `<div class="wide route-info"><div class="row"><strong>${T("当前默认提供商", "Default provider")}</strong><span class="mono">${esc(r.provider)} ${r.port ? `· 127.0.0.1:${r.port}` : ""}</span><small>${esc(r.model)}</small></div>
  ${r.legacy ? `<div class="row"><span class="grow"><small>${T("Lumo 旧对话", "Legacy Lumo chats")} · 127.0.0.1:${r.legacy}</small><p>${r.legacy === statusInfo.port ? T("已指向 Lite，已加载的旧对话需完全重启后再打开。", "Using Lite after a full restart.") : T("旧对话可能继续访问这个端口。退出 Lumo 后可接管并完全重启 ChatGPT。", "Older threads may still use this port. Quit Lumo before switching and restarting.")}</p></span>${linked && (r.legacy === 7375 || S.legacyRoute) ? btn("legacy", S.legacyRoute ? T("恢复旧地址", "Restore address") : T("接管旧对话", "Route old chats")) : ""}</div>` : ""}
  ${warn ? `<p class="danger">${T("默认路由或模型目录已发生变化。请退出其他网关后重新接管。", "Route or catalog changed. Quit the other gateway and reconnect.")}</p>` : ""}</div>`;
  return `${route}${label}<span class="${warn ? "danger" : "hint"}">${warn ? T("配置被外部修改，已暂停同步", "External changes · sync paused") : linked ? T("Codex 已接管 · 按模型变化同步", "Codex connected · sync on model changes") : T("尚未接管 Codex", "Codex disconnected")}</span>${btn(linked ? "detach" : "attach", linked ? T("解除接管", "Disconnect") : T("接管 Codex", "Connect Codex"))}`;
}
const lunaIDs = ["gpt-6-luna", "gpt-5.6-luna"];
let official = null,
  accountBusy = "",
  accountError = "",
  routingDraft = null;
function routing() {
  return (routingDraft ??= {
    hybrid: !!S.hybrid,
    paidFallback: !!S.paidFallback,
    luna: { ...S.luna },
  });
}
function lunaPage(el) {
  const d = routing(),
    a = official,
    free = a?.online && a.plan === "free",
    available = (id) => free && a.models.includes(id);
  const meter = (w, label) => {
    if (!w || !Number.isFinite(w.usedPercent)) return "";
    let rem = Math.max(0, Math.min(100, 100 - w.usedPercent));
    return `<div class="quota"><div class="row"><strong class="grow">${label} · ${w.windowDurationMins || "—"} min</strong><b>${rem}% ${T("剩余", "left")}</b></div><progress value="${rem}" max="100"></progress><small>${w.resetsAt ? T("重置时间 ", "Resets ") + new Date(w.resetsAt * 1000).toLocaleString() : ""}</small></div>`;
  };
  const toggle = (k, label, value, disabled = false) =>
    `<label class="sw"><span>${label}</span><input type="checkbox" data-route="${k}" ${value ? "checked" : ""} ${disabled ? "disabled" : ""}></label>`;
  el.innerHTML = `<div class="card luna-card"><div class="row"><div class="moon">☾</div><div class="grow"><h2>ChatGPT ${esc(a?.plan || "")}</h2><p>${accountBusy === "stopping" ? T("正在取消登录…", "Canceling sign-in…") : accountBusy === "login" ? T("请在浏览器完成官方授权…", "Complete sign-in in your browser…") : accountBusy ? T("正在查询官方账号…", "Checking account…") : a?.online ? T("官方账号已连接", "Connected") + " · " + new Date(a.checked * 1000).toLocaleTimeString() : T("独立登录，不影响桌面端账号", "Separate from your desktop sign-in")}</p></div>${accountBusy === "login" ? btn("openLogin", T("重新打开浏览器", "Reopen browser"), "quiet") + btn("cancelLogin", T("取消登录", "Cancel sign-in"), "danger") : accountBusy ? "" : a?.online ? btn("logout", T("退出账号", "Sign out"), "quiet") : btn("login", T("登录 ChatGPT", "Sign in"), "primary")}</div>
 ${accountError ? `<p class="danger">${esc(accountError)}</p>` : ""}
 ${a?.online ? `<div class="row quotaState">${!free ? T("仅 Free 账号可开启此路由", "Free accounts only") : a.allowed === false ? T("普通额度暂不可用", "Ordinary usage unavailable") : a.allowed === true ? T("官方允许普通用量", "Ordinary usage allowed") : T("普通额度状态未知，实际结果以官方响应为准", "Quota unknown · official response applies")}</div>${meter(a.primary, T("主额度", "Primary"))}${meter(a.secondary, T("次额度", "Secondary"))}<details><summary>${T("官方模型目录", "Official catalog")} · ${a.models.length}</summary><p>${a.models.map(esc).join(" · ") || "—"}</p></details>` : ""}</div>
 <div class="card"><h3>${T("Luna 优先", "Prefer Luna")} <small>Beta</small></h3>${toggle("hybrid", T("启用混合路由", "Enable hybrid routing"), d.hybrid)}<p>${T("仅勾选的 Luna 通过官方账号请求。其余模型仍走所选 API。目录可见不代表一定免费可用。", "Selected Luna models use ChatGPT first. Other models use your API. Catalog visibility is not proof of access.")}</p>
 ${lunaIDs
   .map((id) => {
     let checked = d.luna[id] ?? available(id);
     let has = A()?.models.some(
       (m) => m.on && m.id === id && (!S.dev || !m.alias || m.alias === id),
     );
     return toggle(
       id,
       `<strong>${id}</strong><p>${available(id) ? T("官方目录可见", "Listed") : a?.online ? T("未发现 Free 权限", "No Free listing") : T("待登录", "Sign in first")} · ${has ? esc(A().name) : T("无同名 API", "No matching API")}</p>`,
       checked,
       !d.hybrid || (!checked && !available(id)),
     );
   })
   .join("")}
 ${toggle("paidFallback", T("允许失败时转发给同名付费 API", "Allow paid fallback to matching API"), d.paidFallback, !d.hybrid)}<p>${T("默认关闭。开启后，官方未输出就失败时，当前对话内容可能发送至中转站并计费。图片工具、审核和其他 API 模型仍独立计费。", "Off by default. Before output, failures may forward context to a billed provider. Image, review and other API calls remain separate.")}</p></div>
 <div class="row"><small class="grow">${T("中转站", "API")} · ${esc(A()?.name || "—")}</small>${btn("routeSave", T("保存路由", "Save routing"), "primary")}</div>`;
  el.onchange = (e) => {
    let k = e.target.dataset.route;
    if (!k) return;
    if (lunaIDs.includes(k)) d.luna[k] = e.target.checked;
    else d[k] = e.target.checked;
    lunaPage(el);
  };
}
let ownsLogin = false;
async function stopLogin() {
  if (accountBusy !== "login") return;
  accountBusy = "stopping";
  lunaPage($("section"));
  try {
    await api("cancelLogin");
  } catch (e) {
    if (accountBusy === "stopping") {
      accountBusy = "login";
      accountError = String(e);
      if (page === 5) lunaPage($("section"));
    }
  }
  if (!ownsLogin) await poll();
}
async function loadAccount(op = "account") {
  if (accountBusy) return;
  if (
    op === "logout" &&
    !confirm(
      T(
        "退出网关的官方账号？已选 Luna 会停止服务；如启用了付费回退，请先关闭它。",
        "Sign out of the gateway account? Disable paid fallback first if needed.",
      ),
    )
  )
    return;
  ownsLogin = op === "login";
  accountBusy = op;
  accountError = "";
  if (page === 5) lunaPage($("section"));
  try {
    let result = await api(op);
    if (result.cancelled) {
      notify(
        T(
          "已取消登录，可关闭浏览器授权页。",
          "Sign-in canceled. Close the browser tab.",
        ),
      );
      return;
    }
    if (result.recheck) {
      accountBusy = "account";
      if (page === 5) lunaPage($("section"));
      result = await api("account");
    }
    official = result;
  } catch (e) {
    official = null;
    accountError = String(e);
  } finally {
    ownsLogin = false;
    accountBusy = "";
    if (page === 5) lunaPage($("section"));
  }
}
async function saveRoutes() {
  const d = routing();
  if (accountBusy)
    return notify(T("请等待账号查询完成", "Wait for account check"));
  let n = structuredClone(S);
  n.hybrid = d.hybrid;
  n.paidFallback = d.hybrid && d.paidFallback;
  n.luna = {};
  for (let id of lunaIDs)
    n.luna[id] = !!(
      d.luna[id] ??
      (official?.plan === "free" && official.models.includes(id))
    );
  if (n.hybrid) {
    if (!A()) throw T("请先配置并选择中转站", "Select an API provider first");
    if (!Object.values(n.luna).some(Boolean))
      throw T("请选择一种 Luna", "Select at least one Luna");
    if (!official?.online || official.plan !== "free")
      throw T("请先登录 ChatGPT Free", "Sign in to ChatGPT Free first");
    if (
      n.paidFallback &&
      !S.paidFallback &&
      !confirm(
        T(
          "确认允许自动把请求及上下文发给中转站，并产生费用？",
          "Allow automatic forwarding of context and payment to your API?",
        ),
      )
    )
      return;
  }
  routingDraft = null;
  await save("save", n);
}

function render() {
  theme();
  let labels = T(
    ["API 提供商", "模型管理", "用量与费用", "请求日志", "设置", "混合路由"],
    ["Providers", "Models", "Usage", "Requests", "Settings", "Hybrid"],
  );
  $("nav").innerHTML = [0, 5, 1, 2, 3, 4]
    .map((i) => [labels[i], i])
    .map(([l, i]) => btn("nav", icon(i) + l, i === page ? "current" : "", i))
    .join("");
  main.innerHTML = `<header><h1>${labels[page]}</h1>${page === 0 ? btn("add", T("＋ 添加提供商", "＋ Add provider"), "primary") : page === 1 && A() ? btn("edit", T("管理模型", "Manage models"), "primary", P().indexOf(A())) : page === 4 ? btn("settings", T("保存设置", "Save settings"), "primary") : page > 1 ? btn("refresh", T("刷新", "Refresh")) : ""}</header><section></section>`;
  let el = $("section");
  if (page === 5) return lunaPage(el);
  if (page === 4) return prefs(el);
  if (page > 1) return stats(el);
  if (page === 0)
    el.innerHTML =
      '<div class="link row">' +
      linkUI() +
      "</div>" +
      `<div class="row card luna-card"><div class="moon">☾</div><div class="grow"><h3>${S.hybrid ? T("Luna 优先", "Luna first") : T("纯 API 模式", "API only")}</h3><p>${S.hybrid ? lunaIDs.filter((id) => S.luna?.[id] !== false).join(" · ") + " · " + (S.paidFallback ? T("允许付费回退", "Paid fallback") : T("禁止付费回退", "No paid fallback")) : T("连接 ChatGPT Free，优先使用 Luna", "Connect ChatGPT Free to prefer Luna")}</p></div>${btn("nav", T("混合路由", "Hybrid"), "", 5)}</div>`;
  if (!P().length) {
    el.innerHTML += `<div class="card empty"><img src="logo.png"><h2>${T("连接第一个 API", "Connect your first API")}</h2><p>${T("填入地址和密钥，获取可用模型。选择要在 Codex 中显示的模型后，再接管配置。", "Enter your endpoint and key, select models, then connect Codex.")}</p>${btn("add", T("添加提供商", "Add provider"), "primary")}</div>`;
    return;
  }
  if (page === 1) {
    let p = A();
    if (!p) return;
    el.innerHTML = `<div class="card"><h3>${esc(p.name)}</h3>${p.models.map((m) => `<div class="row line"><span class="grow">${esc(m.display || m.id)}<p>${esc(m.id)} ${S.dev && m.alias ? "→ " + esc(m.alias) : ""}</p></span><span class="${m.on ? "ok" : ""}">${m.on ? T("已启用", "Enabled") : T("未启用", "Off")}</span></div>`).join("")}</div>`;
    return;
  }
  el.innerHTML += P()
    .map(
      (p, i) =>
        `<article class="tile ${p === A() ? "chosen" : ""}" draggable="true" data-index="${i}"><div class="row"><span class="handle">⠿</span><input type="radio" aria-label="${esc(p.name)}" ${p === A() ? "checked" : ""}><div class="grow"><div class="row"><h3>${esc(p.name)}</h3>${p === A() ? `<span class="pill">${T("使用中", "Active")}</span>` : ""}</div><p class="mono">${esc(p.url)}</p></div><small>${esc(tests[p.id] || T("未测试", "Untested"))}</small></div><div class="row" style="margin:16px 0 0 28px"><small class="grow">${p.models.filter((m) => m.on).length} / ${p.models.length} ${T("个模型", "models")} · ${esc(p.proto)} ${p.fallback ? " → " + esc(P().find((q) => q.id === p.fallback)?.name) : ""}</small><div class="actions">${btn("test", T("测试连接", "Test"), "quiet", i)}${btn("edit", T("编辑", "Edit"), "", i)}${btn("more", "•••", "quiet", i)}</div></div></article>`,
    )
    .join("");
}
const isReview = (id) => /(^|\/)codex-auto-review$/i.test(id);
const isImage = (m) => /(^|\/)gpt-image-/i.test(m.id) || m.image === true;
function imageSettings() {
  const d = draft,
    box = $("#imageConfig");
  if (!d || !box) return;
  const provider = d.imageProvider
    ? P().find((p) => p.id === d.imageProvider)
    : d;
  const choices = (provider?.models || [])
    .filter((m) => m.on && isImage(m))
    .map((m) => [m.id, m.id]);
  const missing = d.imageModel && !choices.some(([k]) => k === d.imageModel);
  if (missing)
    choices.push([d.imageModel, d.imageModel + T(" · 未启用", " · disabled")]);
  box.innerHTML = `<h3>${T("Codex 图片工具", "Codex image tool")}</h3><div class="grid">${sel(
    "imageProvider",
    T("图片提供商", "Image provider"),
    d.imageProvider || "",
    [
      ["", T("当前磁贴", "This provider")],
      ...P()
        .filter((p) => p.id !== d.id)
        .map((p) => [p.id, p.name]),
    ],
  )}${sel("imageMode", T("调用方式", "Integration"), d.imageMode || "native", [
    ["native", T("原生 · Responses 图片事件", "Native · Responses images")],
    ["direct", T("上游原生直连 · 同一提供商", "Direct · same provider")],
    ["mcp", T("兼容 · MCP 工具", "Compatibility · MCP")],
  ])}${sel("imageModel", T("默认图片模型", "Default image model"), d.imageModel || "", [["", T("不启用", "Disabled")], ...choices])}</div><p class="${missing ? "danger" : ""}">${missing ? T("请重新选择已启用的图片模型。", "Select an enabled image model.") : d.imageModel ? (d.imageMode === "direct" ? T("使用当前磁贴的 Responses 原生图片工具。计费以提供商账单为准。", "Use native Responses image tools on this provider. Check provider billing.") : d.imageMode === "mcp" ? T("接管时注册 litecodex_images 工具。", "Registers litecodex_images on connect.") : T("在 Codex 中直接描述想画的图片。由文本模型决定是否调用，按所选图片 API 计费。", "Describe the image in Codex. Your text model decides when to call the selected image API.")) : T("先获取并勾选图片模型。非 GPT 图片模型可在模型设置中标记。", "Enable an image model below. Mark other image models under Model settings.")}</p>`;
}
function edit(p) {
  draft = structuredClone(
    p || {
      id: crypto.randomUUID(),
      name: "",
      url: "",
      key: "",
      proto: "auto",
      models: [],
      factor: 1,
      pricing: "auto",
    },
  );
  let d = draft;
  dialog.innerHTML = `<header><h2>${p ? T("编辑提供商", "Edit provider") : T("添加提供商", "Add provider")}</h2>${btn("close", "✕", "quiet")}</header><div class="grid">${field("name", T("磁贴名称", "Name"), d.name)}${sel(
    "proto",
    T("协议", "Protocol"),
    d.proto,
    [
      ["auto", T("自动识别", "Auto")],
      ["responses", "OpenAI Responses"],
      ["chat", "Chat Completions"],
      ["anthropic", "Anthropic Messages"],
    ],
  )}${field("url", T("API 地址 · 例如 https://api.openai.com/v1", "API base URL · https://api.openai.com/v1"), d.url, "url", 'class="wide"')}${field("key", "API Key " + (d.saved ? T("· 留空保留原密钥", "· blank keeps key") : ""), "", "password")}${sel(
    "fallback",
    T("不可用时切换到", "Fallback"),
    d.fallback,
    [
      ["", T("不切换", "None")],
      ...P()
        .filter((q) => q.id !== d.id)
        .map((q) => [q.id, q.name]),
    ],
  )}${sel("pricing", T("计费模板", "Pricing"), d.pricing, [
    ["auto", T("自动识别", "Auto")],
    ["4router", "4Router"],
    ["custom", T("自定义", "Custom")],
  ])}${field("factor", T("费用系数 · 汇总后相乘", "Cost multiplier"), d.factor, "number")}</div><div id="imageConfig" class="card"></div><div class="row line"><h3 class="grow">${T("模型", "Models")}</h3>${btn("fetch", T("测试连接并获取", "Fetch models"))}${btn("batch", T("测试全部", "Test all"))}</div><div class="row"><div class="grow"><input id="search" placeholder="${T("搜索或输入新模型 ID", "Search or enter model ID")}"></div>${btn("manual", "＋")}${btn("all", T("全选", "All"), "quiet")}${btn("none", T("清空选择", "None"), "quiet")}</div><div id="models"></div><div class="bottom"><p id="msg" role="status"></p><div class="actions">${btn("close", T("取消", "Cancel"), "quiet")}${btn("commit", T("保存磁贴", "Save provider"), "primary")}</div></div>`;
  dialog.showModal();
  dialog.scrollTop = 0;
  models();
  $("#search").oninput = models;
}
function models() {
  imageSettings();
  let q = $("#search").value.toLowerCase();
  $("#models").innerHTML = draft.models
    .map((m, i) =>
      !m.id.toLowerCase().includes(q)
        ? ""
        : `<div class="line" data-model="${i}"><div class="row"><span class="handle" draggable="true">⠿</span><label class="grow" style="overflow-wrap:anywhere"><input data-k="on" type="checkbox" ${m.on ? "checked" : ""}> ${esc(m.id)} ${isReview(m.id) ? `<span class="pill" style="display:inline-flex">${T("自动审核 · 隐藏", "Auto-review · hidden")}</span>` : isImage(m) ? `<span class="pill" style="display:inline-flex">${T("图片", "Image")}</span>` : ""}</label><small data-result>${esc(m.result || "")}</small>${btn("one", T("测试", "Test"), "quiet", i)}${btn("up", "↑", "quiet", i)}${btn("down", "↓", "quiet", i)}${btn("remove", "×", "quiet danger", i)}</div><details><summary>${T("模型设置", "Model settings")}</summary><div class="grid">${isReview(m.id) ? `<p class="wide">${T("审核专用 · 使用原始模板和 Responses 协议，不会设为聊天模型。", "Review only · uses the original template and Responses API.")}</p>${field("rates", T("自定义 ¥/M：输入,输出,缓存读,创建", "¥/M: in,out,read,write"), m.rates, "text", 'class="wide"')}` : `${/(^|\/)gpt-image-/i.test(m.id) ? "" : `<label class="wide"><input type="checkbox" data-k="image" ${m.image ? "checked" : ""}> ${T("图片生成模型 · 使用 Images API", "Image model · use Images API")}</label>`}${field("display", T("显示名称", "Display name"), m.display)}${field("context", T("上下文 · 空白使用模板", "Context · template if blank"), m.context, "number")}${S.dev ? field("alias", T("映射为（Codex 模型 ID）", "Alias in Codex"), m.alias) : ""}${field("rates", T("自定义 ¥/M：输入,输出,缓存读,创建 或单个按次价", "¥/M: in,out,read,write or single per-call price"), m.rates, "text", 'class="wide"')}<label class="wide">${T("覆盖提示词 · 留空自动套用模板", "Override prompt · blank uses template")} {Model}<textarea rows="3" data-k="prompt">${esc(m.prompt)}</textarea></label>`}</div></details></div>`,
    )
    .join("");
}
function prefs(el) {
  el.innerHTML = `<div class="card"><h3>${T("外观与启动", "Appearance & startup")}</h3><div class="grid">${sel(
    "theme",
    T("主题", "Theme"),
    S.theme,
    [
      ["auto", T("跟随系统", "System")],
      ["light", T("浅色", "Light")],
      ["dark", T("深色", "Dark")],
    ],
  )}${sel("lang", T("语言", "Language"), S.lang, [
    ["zh", "简体中文"],
    ["en", "English"],
  ])}</div>${sw("startup", T("登录 Windows 时静默启动", "Launch silently at login"))}${sw("dev", T("开发者模式 · 启用模型映射", "Developer mode · model aliases"))}${sw("private", T("隐私模式 · 停止记录日志及统计", "Privacy · stop logging and statistics"))}</div><div class="card"><h3>${T("本地网关", "Local gateway")}</h3><div class="grid">${field("port", T("端口", "Port"), S.port, "number")}${field("timeout", T("超时（秒）", "Timeout (s)"), S.timeout, "number")}${field("retry", T("失败重试（0–3）", "Retries (0–3)"), S.retry, "number")}${field("feed", T("更新源（HTTPS JSON）", "Update feed (HTTPS JSON)"), S.feed)}</div>${sw("autoUpdate", T("打开窗口时检查更新", "Check updates on open"))}<div class="row">${btn("update", T("检查更新", "Check updates"))}${btn("restart", T("启动 / 重启 ChatGPT", "Launch / restart ChatGPT"))}</div></div><div class="card"><h3>${T("数据管理", "Data")}</h3><p class="hint">${T("导出不含密钥、日志及统计。导入后需重新填写密钥。", "Exports exclude keys, logs and usage. Enter keys after import.")}</p><div class="row">${btn("export", T("导出配置", "Export"))}${btn("import", T("导入配置", "Import"))}${btn("clear", T("清空日志和统计", "Clear all history"), "danger")}</div></div>`;
}
const rates = {
  "gpt-5.6-luna": [0.1, 0.6, 0.01, 0.125],
  "gpt-6-astra": [5, 25, 0.5, 6.25],
  "gpt-6-luna": [0.05, 0.25, 0.005, 0.0625],
  "gpt-6-sol": [1, 5, 0.1, 1.25],
  "gpt-6.1-sol": [1, 5, 0.05, 1.25],
  "gpt-6.1-terra": [0.5, 2.5, 0.025, 0.625],
  "gpt-6.2-astra": [4, 20, 0.2, 5],
  "gpt-6.2-sol": [1, 5, 0.05, 1.25],
  "gpt-6.3-astra": [4, 20, 0.2, 5],
  "gpt-image-2": [0.25],
  "gpt-image-2.5-sunburst": [0.25],
  "gpt-image-2.6-sunburst": [0.25],
  "codex-auto-review": [0.1, 0.6, 0, 0.125],
};
const is4 = (p) =>
    p.pricing === "4router" ||
    (p.pricing !== "custom" && /4router/i.test(p.name + " " + p.url)),
  num = (n) => Number(n).toLocaleString(),
  money = (n) => "¥" + n.toFixed(6);
let sourceFilter = "all";
const sourceNames = () => ({
  all: T("全部", "All"),
  api: T("常规 API", "API"),
  free: "ChatGPT Free",
  probe: T("模型测试", "Probes"),
  review: T("审核", "Review"),
  image: T("图片", "Images"),
  fallback: T("付费回退", "Paid fallback"),
  backup: T("备用提供商", "Backup"),
  legacy: T("旧版 · 未分类", "Legacy"),
});
function sourceTotals(d) {
  if (sourceFilter === "all") return d.totals;
  if (sourceFilter !== "legacy") return d.sources?.[sourceFilter] || {};
  const totals = structuredClone(d.totals);
  for (const source of Object.values(d.sources || {}))
    for (const [id, models] of Object.entries(source))
      for (const [m, v] of Object.entries(models)) {
        const a = totals[id]?.[m];
        if (!a) continue;
        a.n -= v.n;
        a.missing -= v.missing;
        a.counts = a.counts.map((n, i) => n - v.counts[i]);
        if (a.n <= 0) delete totals[id][m];
      }
  return totals;
}
async function stats(el) {
  let d = await api("stats");
  if (!el.isConnected) return;
  const names = sourceNames();
  const filters = `<div class="row filterbar">${Object.entries(names)
    .map(
      ([k, v]) =>
        `<button data-source="${k}" class="${k === sourceFilter ? "primary" : "quiet"}">${v}</button>`,
    )
    .join("")}</div>`;
  el.onclick = (e) => {
    const k = e.target.closest("[data-source]")?.dataset.source;
    if (k) {
      sourceFilter = k;
      stats(el);
    }
  };
  if (page === 3) {
    let rows = d.rows.filter(
      (r) => sourceFilter === "all" || (r.kind || "legacy") === sourceFilter,
    );
    el.innerHTML =
      filters +
      `<div class="card"><p>${T("最近 500 条 · 请求 → 发送给上游的型号（估价依据）→ 上游回报", "Last 500 · requested → sent (pricing basis) → reported")}</p><table><tr>${T(
        ["时间 / 来源", "提供商与型号", "状态", "耗时", "Token"],
        ["Time / source", "Provider and model", "Status", "Latency", "Tokens"],
      )
        .map((t) => `<th>${t}</th>`)
        .join(
          "",
        )}</tr>${rows.map((r) => `<tr><td>${new Date(r.time).toLocaleString()}<p>${esc(names[r.kind || "legacy"])}</p></td><td><b>${esc(r.name)}</b><p>${esc(r.requested || "—")} → ${esc(r.model)} → <span class="${r.returned && r.returned !== r.model ? "danger" : ""}">${esc(r.returned || "—")}</span></p></td><td class="${r.status === 200 ? "ok" : "danger"}">${r.status}</td><td>${r.ms} ms</td><td>${r.missing ? "—" : num(r.counts.reduce((x, y) => x + y, 0))}<p>${r.counts.map(num).join(" / ")}</p></td></tr>`).join("")}</table></div>`;
    return;
  }
  let cost = 0,
    tokens = 0,
    missing = 0,
    html = "";
  for (let [id, group] of Object.entries(sourceTotals(d))) {
    if (!Object.keys(group).length) continue;
    let p = P().find((q) => q.id === id) || {
      name: Object.values(group)[0].name,
      models: [],
      factor: 1,
    };
    let sum = 0,
      rows = "";
    for (let [m, v] of Object.entries(group)) {
      let custom = p.models.find((x) => x.id === m)?.rates,
        rate =
          id === "official-free"
            ? [0]
            : custom
              ? custom.split(/[,，]/).map(Number)
              : is4(p) && (isReview(m) || Object.hasOwn(rates, m))
                ? rates[isReview(m) ? "codex-auto-review" : m]
                : null;
      let c = v.counts;
      if (!v.n) continue;
      tokens += c.reduce((a, b) => a + b, 0);
      let amount =
        rate?.length === 1
          ? v.n * rate[0]
          : rate?.length === 4
            ? c.reduce((a, b, i) => a + b * rate[i], 0) / 1e6
            : null;
      missing += amount === null ? v.n : rate.length === 1 ? 0 : v.missing;
      sum += amount || 0;
      rows += `<div class="line row"><div class="grow"><strong>${esc(m)}</strong> · ${v.n} ${T("次", "calls")}<p>${c.map(num).join(" / ")}</p></div><div class="amount"><b>${num(c.reduce((x, y) => x + y, 0))} Token</b><p>${amount === null ? "—" : money(amount * (p.factor ?? 1))}</p></div></div>`;
    }
    let subtotal = sum * (p.factor ?? 1);
    cost += subtotal;
    html += `<div class="card"><h3>${esc(p.name)} ${is4(p) ? "· 4Router" : ""}</h3><p>${T("输入 / 输出 / 缓存读取 / 缓存创建", "Input / output / cache read / cache write")}</p>${rows}<div class="actions">${money(sum)} × ${p.factor ?? 1} = <b>${money(subtotal)}</b></div></div>`;
  }
  el.innerHTML =
    filters +
    `<div class="grid"><div class="card">Tokens<div class="metric">${num(tokens)}</div></div><div class="card">${T("估算费用", "Estimated cost")}<div class="metric">${money(cost)}</div></div></div><p class="hint">${T("每行按系数后显示；仅计经过 Lite 的请求，旧版未分类。按当前单价及系数重算。动态计费使用截图可见档；缺少单价或用量的请求：", "Current prices and factors. Visible tier only. Unpriced or missing usage: ")}${missing}</p>${html}<details class="card"><summary>4Router · ¥ / 1M ${T("或按次", "or per call")}</summary>${Object.entries(
      rates,
    )
      .map(
        ([m, r]) =>
          `<div class="line row"><span class="grow">${m}</span>${r.join(" / ")}</div>`,
      )
      .join("")}</details>`;
}
function collect(root, obj) {
  for (let el of root.querySelectorAll("[data-k]")) {
    let t = el.closest("[data-model]"),
      o = t ? obj.models[+t.dataset.model] : obj;
    o[el.dataset.k] =
      el.type === "checkbox"
        ? el.checked
        : el.type === "number" && el.value !== ""
          ? +el.value
          : el.type === "password"
            ? el.value
            : el.value.trim();
  }
}
function check(p) {
  if (!p.name || !p.url) throw T("请填写名称和地址", "Name and URL required");
  if (p.saved && !p.key && P().find((x) => x.id === p.id)?.url !== p.url)
    throw T(
      "地址已变化，请重新填写密钥",
      "Enter the key again for the new URL",
    );
  if (!Number.isFinite(p.factor) || p.factor < 0)
    throw T("系数无效", "Invalid multiplier");
  for (let m of p.models)
    if (
      m.rates &&
      !/^\d+(?:\.\d+)?(?:[,，]\s*\d+(?:\.\d+)?){3}$|^\d+(?:\.\d+)?$/.test(
        m.rates,
      )
    )
      throw T("请输入 1 个或 4 个非负单价", "Enter 1 or 4 nonnegative prices");
}
async function probe(p, model = "") {
  return api("probe", { p, model });
}
async function one(d, m) {
  let i = d.models.indexOf(m),
    el = $(`[data-model="${i}"] [data-result]`);
  if (el) el.textContent = "…";
  try {
    let r = isImage(m)
      ? await api("probe_image", { p: d, model: m.id })
      : await probe(d, m.id);
    if (r.file) notify(r.file);
    m.result = `✓ ${r.ms} ms · ${r.proto}`;
  } catch (e) {
    m.result = "✕ " + String(e).slice(0, 80);
  }
  if (el) el.textContent = m.result;
}
async function update(manual) {
  if (!S.feed) {
    if (manual)
      notify(T("请先填写并保存更新源", "Save an update feed URL first"));
    return;
  }
  let v = String(await api("update", S.feed)).replace(/^v/, "");
  if (manual || v.localeCompare("2.0.1", undefined, { numeric: true }) > 0)
    notify(T("当前 2.0.1 · 更新源 ", "Current 2.0.1 · Feed ") + v);
}
async function action(op, i) {
  let p = P()[i],
    d = draft;
  if (d && dialog.open) collect(dialog, d);
  switch (op) {
    case "openLogin":
      return api("openLogin");
    case "cancelLogin":
      return stopLogin();
    case "login":
    case "logout":
      return loadAccount(op);
    case "routeSave":
      return saveRoutes();
    case "nav":
      page = i;
      render();
      if (i === 5) await loadAccount();
      break;
    case "refresh":
      if (page === 5) return loadAccount();
      render();
      break;
    case "add":
      edit();
      break;
    case "edit":
      edit(p);
      break;
    case "close":
      dialog.close();
      draft = null;
      break;
    case "more":
      draft = null;
      dialog.innerHTML = `<header><h2>${esc(p.name)}</h2>${btn("close", "✕", "quiet")}</header><div class="actions">${btn("raise", T("上移", "Move up"), "", i)}${btn("lower", T("下移", "Move down"), "", i)}${btn("copy", T("复制（不含密钥）", "Copy without key"), "", i)}${btn("delete", T("删除", "Delete"), "danger", i)}</div><p id="msg"></p>`;
      dialog.showModal();
      break;
    case "raise":
    case "lower":
      return move(i, i + (op === "raise" ? -1 : 1));
    case "copy":
      dialog.close();
      edit({
        ...p,
        id: crypto.randomUUID(),
        name: p.name + " (2)",
        saved: false,
        key: "",
      });
      break;
    case "delete":
      if (confirm(T("确认删除此提供商？", "Delete provider?"))) {
        if (p === A() && statusInfo.link === "on")
          throw T(
            "请先切换提供商或解除接管",
            "Switch providers or disconnect first",
          );
        P().splice(i, 1);
        for (let q of P()) {
          if (q.fallback === p.id) q.fallback = "";
          if (q.imageProvider === p.id) {
            q.imageProvider = "";
            q.imageModel = "";
          }
        }
        if (p.id === S.active) S.active = P()[0]?.id || "";
        await save();
      }
      break;
    case "test":
      tests[p.id] = "…";
      render();
      try {
        let r = await probe(p);
        tests[p.id] = `✓ ${r.ms} ms`;
      } catch (e) {
        tests[p.id] = String(e).slice(0, 65);
      }
      render();
      break;
    case "fetch":
      check(d);
      notify(T("正在获取模型…", "Fetching models…"));
      {
        let r = await probe(d);
        if (d !== draft) return;
        collect(dialog, d);
        let ids = new Set(d.models.map((m) => m.id));
        for (let id of new Set(r.ids))
          if (!ids.has(id))
            d.models.push({
              id,
              on:
                /^(?:.*\/)?gpt-/i.test(id) ||
                (isReview(id) && !d.models.some((x) => x.on && isReview(x.id))),
            });
        models();
        notify(
          `${r.ids.length} ${T("个模型 · 保留已有配置", "models · kept existing settings")} · ${r.ms} ms`,
        );
      }
      break;
    case "batch":
    case "one":
      check(d);
      if (
        op === "one" &&
        isImage(d.models[i]) &&
        !confirm(
          T(
            "测试将实际生成并保存一张图片，可能产生费用。继续？",
            "Generate and save one billable image?",
          ),
        )
      )
        return;
      if (
        op === "batch" &&
        !confirm(
          T(
            "将逐个测试文本模型，可能计费。图片模型请单独测试。继续？",
            "Test text models only? Requests may be billed. Test images individually.",
          ),
        )
      )
        return;
      for (let m of op === "one"
        ? [d.models[i]]
        : d.models.filter((m) => !isImage(m))) {
        if (draft !== d || !dialog.open) break;
        await one(d, m);
      }
      break;
    case "manual":
      {
        let id = $("#search").value.trim();
        if (id && !d.models.some((m) => m.id === id))
          d.models.push({ id, on: true });
        $("#search").value = "";
        models();
      }
      break;
    case "all":
    case "none":
      d.models.forEach((m) => (m.on = op === "all"));
      models();
      break;
    case "up":
    case "down":
      {
        let j = i + (op === "up" ? -1 : 1);
        if (d.models[j])
          [d.models[j], d.models[i]] = [d.models[i], d.models[j]];
        models();
      }
      break;
    case "remove":
      d.models.splice(i, 1);
      models();
      break;
    case "commit":
      if (d.models.filter((m) => m.on && isReview(m.id)).length > 1)
        throw T(
          "每张磁贴只可启用一个自动审核模型",
          "Enable only one auto-review model per provider",
        );
      if (d.imageMode === "direct" && d.imageModel && d.imageProvider)
        throw T(
          "直连模式请选择当前磁贴作为图片提供商",
          "Direct mode requires this provider",
        );
      check(d);
      if (
        d.imageModel &&
        !(
          d.imageProvider ? P().find((p) => p.id === d.imageProvider) : d
        )?.models.some((m) => m.on && isImage(m) && m.id === d.imageModel)
      )
        throw T(
          "请重新选择图片模型或关闭图片工具",
          "Choose an enabled image model or disable the tool",
        );
      {
        let next = structuredClone(S),
          j = P().findIndex((q) => q.id === d.id);
        next.providers[j < 0 ? P().length : j] = d;
        if (
          !next.active ||
          (!next.providers
            .find((x) => x.id === next.active)
            ?.models.some((m) => m.on && !isImage(m) && !isReview(m.id)) &&
            d.models.some((m) => m.on && !isImage(m) && !isReview(m.id)))
        )
          next.active = d.id;
        await save("save", next);
      }
      break;
    case "legacy": {
      if (
        !confirm(
          S.legacyRoute
            ? T("将 Lumo 的地址恢复到 7375？", "Restore Lumo to 7375?")
            : T(
                `请先退出 LumoSwitch。将 config.toml 的 lumoswitch 本机地址从 7375 改至 ${S.port}，让旧对话使用 Lite。只修改地址，保留历史。随后需要完全重启 ChatGPT。`,
                `Quit LumoSwitch first. Redirect the old local endpoint from 7375 to ${S.port}? Restart ChatGPT afterwards.`,
              ),
        )
      )
        return;
      return save("save", { ...S, legacyRoute: !S.legacyRoute });
    }
    case "attach":
    case "detach":
      if (
        confirm(
          op === "attach"
            ? T(
                "更新 .codex/config.toml 的提供商、模型和目录路径。若选择了 MCP 兼容模式，还会注册本地 litecodex_images 工具。继续？",
                "Connect Codex, generate a separate catalog and register litecodex_images only in MCP mode?",
              )
            : T("恢复接管前的配置字段？", "Restore previous Codex fields?"),
        )
      )
        await save(op);
      break;
    case "settings":
      {
        let n = structuredClone(S);
        collect(main, n);
        if (
          !Number.isInteger(n.port) ||
          !Number.isInteger(n.retry) ||
          n.retry < 0 ||
          n.retry > 3 ||
          !Number.isInteger(n.timeout) ||
          n.timeout < 5 ||
          n.timeout > 3600
        )
          throw T(
            "请检查端口、重试次数和超时（5–3600 秒）",
            "Check port, retries and timeout (5–3600 s)",
          );
        await save("save", n);
      }
      break;
    case "clear":
      if (
        confirm(T("永久清除用量和日志？", "Clear usage and logs permanently?"))
      ) {
        await api("clear");
        notify("✓");
      }
      break;
    case "import":
      $("#file").click();
      break;
    case "export":
      {
        let blob = new Blob(
            [
              JSON.stringify(
                { providers: P().map(({ saved, key, secret, ...p }) => p) },
                null,
                2,
              ),
            ],
            { type: "application/json" },
          ),
          a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = "LiteCodexGateway.json";
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 5000);
      }
      break;
    case "update":
      await update(true);
      break;
    case "restart":
      await restart(false);
      break;
  }
}
$("#file").onchange = async (e) => {
  let f = e.target.files[0];
  e.target.value = "";
  if (!f) return;
  let list = JSON.parse(await f.text()).providers;
  if (!Array.isArray(list) || !list.length) throw "Invalid JSON";
  let n = structuredClone(S),
    ids = new Map(list.map((p) => [p.id, crypto.randomUUID()]));
  for (let p of list) {
    if (
      typeof p.name !== "string" ||
      typeof p.url !== "string" ||
      !Array.isArray(p.models) ||
      p.models.some((m) => typeof m.id !== "string")
    )
      throw "Invalid provider";
    let q = {
      id: ids.get(p.id),
      name: p.name,
      url: p.url,
      proto: p.proto || "auto",
      factor: Number(p.factor ?? 1),
      pricing: p.pricing || "auto",
      fallback: ids.get(p.fallback) || "",
      imageMode: ["mcp", "direct"].includes(p.imageMode)
        ? p.imageMode
        : "native",
      imageProvider: ids.get(p.imageProvider) || "",
      imageModel:
        p.imageProvider && !ids.has(p.imageProvider)
          ? ""
          : String(p.imageModel || ""),
      models: p.models,
    };
    check(q);
    n.providers.push(q);
  }
  if (!n.active) n.active = n.providers[0].id;
  await save("save", n);
};
document.onclick = async (e) => {
  let b = e.target.closest("button"),
    tile = e.target.closest("article");
  if (b) {
    b.disabled = true;
    try {
      await action(b.dataset.op, +b.dataset.i);
    } finally {
      b.disabled = false;
    }
  } else if (tile) {
    let p = P()[+tile.dataset.index];
    if (!p.models.some((m) => m.on && !isImage(m) && !isReview(m.id))) {
      render();
      return notify(
        T(
          "此磁贴没有启用文本模型，请在文本磁贴中选择它作为图片提供商",
          "No text models. Select this as the image provider on a text tile.",
        ),
      );
    }
    if (p !== A()) {
      S.active = p.id;
      await save();
    }
  }
};
dialog.oninput = () => {
  if (draft) collect(dialog, draft);
};
dialog.onchange = (e) => {
  if (!draft) return;
  collect(dialog, draft);
  let k = e.target.dataset.k;
  if (k === "imageProvider") draft.imageModel = "";
  if (["imageProvider", "imageModel", "imageMode", "on", "image"].includes(k))
    imageSettings();
};
dialog.oncancel = () => (draft = null);
async function move(i, j) {
  if (!P()[j] || i === j) return;
  P().splice(j, 0, P().splice(i, 1)[0]);
  await save();
}
main.ondragstart = (e) => {
  drag = +e.target.closest("article").dataset.index;
  e.dataTransfer.setData("text/plain", String(drag));
};
main.ondragover = (e) => e.preventDefault();
main.ondrop = (e) => {
  e.preventDefault();
  let t = e.target.closest("article");
  if (t && Number.isInteger(drag)) move(drag, +t.dataset.index);
  drag = null;
};
(async () => {
  S = await api("get");
  await poll();
  render();
  setInterval(() => {
    if (!dialog.open && !document.hidden) poll();
  }, 4000);
  if (S.autoUpdate) await update(false);
})();

let modelDrag = null;
dialog.ondragstart = (e) => {
  let row = e.target.closest("[data-model]");
  if (!row || !e.target.matches(".handle")) return;
  modelDrag = Number(row.dataset.model);
  e.dataTransfer.setData("text/plain", String(modelDrag));
};
dialog.ondragover = (e) => {
  if (modelDrag !== null) e.preventDefault();
};
dialog.ondrop = (e) => {
  e.preventDefault();
  let row = e.target.closest("[data-model]");
  if (row && modelDrag !== null && draft) {
    collect(dialog, draft);
    draft.models.splice(
      Number(row.dataset.model),
      0,
      draft.models.splice(modelDrag, 1)[0],
    );
    models();
  }
  modelDrag = null;
};
document.ondragend = () => {
  modelDrag = null;
  drag = null;
};
