#![windows_subsystem = "windows"]
use serde_json::{json, Value as V};
use std::{
    fs,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WebviewUrl, WebviewWindowBuilder,
};
mod bridge;
mod gateway;
mod images;
mod luna;
mod native;
mod settings;
mod wire;
type R<T> = Result<T, String>;
fn err(e: impl ToString) -> String {
    e.to_string()
}
fn uid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn text(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
fn arr(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn active(s: &V) -> R<&V> {
    arr(&s["providers"])
        .iter()
        .find(|p| p["id"] == s["active"])
        .ok_or("请先选择提供商".into())
}
const REVIEW: &str = "codex-auto-review";
fn is_review(id: &str) -> bool {
    id.rsplit('/')
        .next()
        .is_some_and(|x| x.eq_ignore_ascii_case(REVIEW))
}
fn alias<'a>(a: &'a V, s: &V) -> &'a str {
    if is_review(text(&a["id"])) {
        return REVIEW;
    }
    if s["dev"] == true && !text(&a["alias"]).is_empty() && !is_review(text(&a["alias"])) {
        text(&a["alias"])
    } else {
        text(&a["id"])
    }
}
fn store(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
        .join("LiteCodexGateway")
        .join(name)
}
fn load(n: &str, default: V) -> V {
    fs::read(store(n))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(default)
}
static STATE: LazyLock<Mutex<V>> = LazyLock::new(|| {
    Mutex::new(load(
        "state.json",
        json!({"providers":[],"active":"","port":15721,"timeout":180,"retry":1,"theme":"auto","lang":"zh"}),
    ))
});
fn state() -> V {
    STATE.lock().unwrap().clone()
}
static ONLINE: Mutex<u16> = Mutex::new(0);
static NOTICE: Mutex<String> = Mutex::new(String::new());
fn public(mut s: V) -> V {
    for p in s["providers"].as_array_mut().unwrap() {
        p["saved"] = json!(p["secret"].is_array());
        p.as_object_mut().unwrap().remove("secret");
    }
    s
}
fn run(exe: &str, args: &[&str]) -> R<()> {
    let o = Command::new(exe)
        .args(args)
        .creation_flags(0x08000000)
        .output()
        .map_err(err)?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).into_owned())
    }
}
fn startup(on: bool) -> R<()> {
    let k = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if on {
        run(
            "reg.exe",
            &[
                "add",
                k,
                "/v",
                "LiteCodexGateway",
                "/t",
                "REG_SZ",
                "/d",
                &format!(
                    "\"{}\" --silent",
                    std::env::current_exe().map_err(err)?.display()
                ),
                "/f",
            ],
        )
    } else if run("reg.exe", &["query", k, "/v", "LiteCodexGateway"]).is_ok() {
        run("reg.exe", &["delete", k, "/v", "LiteCodexGateway", "/f"])
    } else {
        Ok(())
    }
}
fn show(a: &AppHandle) {
    if let Some(w) = a.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(a, "main", WebviewUrl::default())
        .title("LiteCodexGateway")
        .disable_drag_drop_handler()
        .inner_size(1030., 730.)
        .min_inner_size(760., 540.)
        .center()
        .build();
}
fn menu(a: &AppHandle, s: &V) -> tauri::Result<Menu<tauri::Wry>> {
    let m = Menu::new(a)?;
    let en = s["lang"] == "en";
    let add = |i: &str, t: &str| m.append(&MenuItem::with_id(a, i, t, true, None::<&str>)?);
    add("show", "LiteCodexGateway")?;
    for p in arr(&s["providers"]) {
        add(
            &format!("pick:{}", text(&p["id"])),
            &format!(
                "{} {}",
                if p["id"] == s["active"] { "●" } else { "○" },
                text(&p["name"]).replace('&', "&&")
            ),
        )?
    }
    add("exit", if en { "Quit" } else { "退出程序" })?;
    Ok(m)
}
fn hydrate(p: &mut V, old: &V) -> R<()> {
    let key = text(&p["key"]).to_owned();
    let prev = arr(&old["providers"])
        .iter()
        .find(|v| v["id"] == p["id"] && v["url"] == p["url"]);
    p["secret"] = if !key.is_empty() {
        json!(settings::crypt(key.as_bytes(), true)?)
    } else {
        prev.map(|x| x["secret"].clone()).unwrap_or(V::Null)
    };
    p.as_object_mut().ok_or("Invalid provider")?.remove("key");
    Ok(())
}
fn apply(a: &AppHandle, mut s: V, action: &str) -> R<bool> {
    let mut guard = STATE.lock().unwrap();
    let old = &*guard;
    let port = s["port"]
        .as_u64()
        .filter(|v| (1024..=65535).contains(v))
        .ok_or("Port: 1024–65535")? as u16;
    for p in s["providers"].as_array_mut().ok_or("Invalid data")? {
        hydrate(p, old)?;
        gateway::base(p)?;
        if text(&p["name"]).trim().is_empty() {
            return Err("Name required".into());
        }
    }
    let listener = if port != *ONLINE.lock().unwrap() {
        Some(std::net::TcpListener::bind(("127.0.0.1", port)).map_err(err)?)
    } else {
        None
    };
    if old["startup"] != s["startup"] {
        startup(s["startup"] == true)?
    }
    if old["schemaVersion"] != 2
        && store("state.json").exists()
        && !store("before-2.0.json").exists()
    {
        fs::copy(store("state.json"), store("before-2.0.json")).map_err(err)?;
    }
    if action == "detach" {
        s["legacyRoute"] = json!(false);
    }
    s["schemaVersion"] = json!(2);
    let changed = settings::sync(old, &s, action)?;
    settings::save(&store("state.json"), s.to_string().as_bytes())?;
    *guard = s.clone();
    drop(guard);
    if let Some(l) = listener {
        gateway::serve(l)
    }
    if let Some(t) = a.tray_by_id("tray") {
        let _ = t.set_menu(Some(menu(a, &s).map_err(err)?));
    }
    Ok(changed)
}
#[tauri::command]
async fn api(app: AppHandle, op: String, mut data: V) -> R<V> {
    let s = state();
    match op.as_str() {
        "get" => Ok(public(s)),
        "openLogin" => luna::open_login().await,
        "cancelLogin" => Ok(luna::cancel_login()),
        "login" | "logout" | "account" => luna::account(&op).await,
        "status" => Ok(
            json!({"loginState":luna::login_state(),"route":settings::route_info(),"images":settings::image_attached(),"link":settings::status(&s),"port":*ONLINE.lock().unwrap(),"notice":std::mem::take(&mut *NOTICE.lock().unwrap())}),
        ),
        "save" | "attach" | "detach" => apply(&app, data, &op).map(|v| json!(v)),
        "probe_image" => {
            hydrate(&mut data["p"], &s)?;
            data["p"]["_kind"] = json!("probe");
            let start = Instant::now();
            let model = text(&data["model"]);
            let v = images::execute(
                &data["p"],
                model,
                &json!({"prompt":"A tiny blue circle centered on white, simple icon"}),
                180,
            )
            .await?;
            Ok(
                json!({"ms":start.elapsed().as_millis(),"proto":"Images API","file":v["content"][0]["text"]}),
            )
        }
        "probe" => {
            hydrate(&mut data["p"], &s)?;
            gateway::probe(&data["p"], text(&data["model"])).await
        }
        "stats" => Ok(gateway::stats()),
        "clear" => {
            gateway::clear();
            Ok(V::Null)
        }
        "codex" => {
            let en = s["lang"] == "en";
            static RESTART: Mutex<()> = Mutex::new(());
            let result = tauri::async_runtime::spawn_blocking(|| {
                let Ok(_guard) = RESTART.try_lock() else {
                    return Some(14);
                };
                let windows =
                    std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
                Command::new(
                    PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
                )
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    include_str!("restart.ps1"),
                ])
                .creation_flags(0x08000000)
                .output()
                .ok()
                .and_then(|o| o.status.code())
            })
            .await
            .ok()
            .flatten();
            let (zh,english)=match result {
                Some(0)=>return Ok(json!(true)),
                Some(10)=>("未找到 ChatGPT / Codex 桌面应用。请从开始菜单手动打开 ChatGPT。","ChatGPT / Codex desktop entry missing. Open ChatGPT from Start."),
                Some(11)=>("多轮关闭后仍检测到 ChatGPT / Codex，已取消重复启动。请检查桌面应用是否以管理员身份运行。","Desktop processes remain after repeated attempts. Relaunch cancelled. Check if the desktop app is elevated."),
                Some(14)=>("正在重启，请勿重复点击。","Restart already in progress."),
                Some(12)=>("已发送启动请求，但未检测到 ChatGPT 启动。请从开始菜单打开 ChatGPT。","Launch requested, but ChatGPT was not detected. Open it from Start."),
                _=>("无法自动重启 ChatGPT，请从系统托盘退出后手动打开。","Could not restart ChatGPT. Quit it from the tray and reopen it manually.")};
            Err(if en { english } else { zh }.into())
        }
        "update" => {
            let u = reqwest::Url::parse(text(&data)).map_err(err)?;
            if u.scheme() != "https" {
                return Err("HTTPS required".into());
            }
            let v = gateway::CLIENT
                .get(u)
                .timeout(Duration::from_secs(12))
                .send()
                .await
                .map_err(err)?
                .error_for_status()
                .map_err(err)?
                .json::<V>()
                .await
                .map_err(err)?;
            Ok(json!(v
                .get("version")
                .or(v.get("tag_name"))
                .ok_or("version missing")?))
        }
        _ => Err("Unknown command".into()),
    }
}
fn main() {
    let _ = fs::create_dir_all(store(""));
    let lockfile = store("running.lock");
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(_instance) = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .share_mode(0)
        .open(lockfile)
    else {
        let _ = fs::write(store("show"), []);
        return;
    };
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![api])
        .setup(|app| {
            let s = state();
            let a = app.handle();
            let port = s["port"].as_u64().unwrap_or(15721) as u16;
            if let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", port)) {
                gateway::serve(l)
            }
            TrayIconBuilder::with_id("tray")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("LiteCodexGateway")
                .menu(&menu(a, &s)?)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|t, e| {
                    if matches!(
                        e,
                        TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        }
                    ) {
                        show(t.app_handle())
                    }
                })
                .on_menu_event(|a, e| match e.id.as_ref() {
                    "show" => show(a),
                    "exit" => a.exit(0),
                    id => {
                        if let Some(k) = id.strip_prefix("pick:") {
                            let mut s = public(state());
                            s["active"] = json!(k);
                            let msg = match apply(a, s, "save") {
                                Ok(true) => "restart".into(),
                                Ok(false) => "reload".into(),
                                Err(e) => e,
                            };
                            let open = msg != "reload";
                            *NOTICE.lock().unwrap() = msg;
                            if open {
                                show(a)
                            }
                        }
                    }
                })
                .build(app)?;
            if !std::env::args().any(|x| x == "--silent") || *ONLINE.lock().unwrap() == 0 {
                show(a)
            }
            let handle = a.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(2));
                if fs::remove_file(store("show")).is_ok() {
                    show(&handle)
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("WebView2")
        .run(|_, e| {
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = e
            {
                api.prevent_exit()
            }
        });
}
