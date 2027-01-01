use super::*;
use toml_edit::{value, DocumentMut, Item, Table};
use windows_sys::Win32::{
    Foundation::LocalFree, Security::Cryptography::*, Storage::FileSystem::*,
};
pub fn crypt(input: &[u8], encrypt: bool) -> R<Vec<u8>> {
    unsafe {
        let a = CRYPT_INTEGER_BLOB {
            cbData: input.len() as _,
            pbData: input.as_ptr() as _,
        };
        let mut b = std::mem::zeroed();
        let n = std::ptr::null();
        let ok = if encrypt {
            CryptProtectData(&a, n, n.cast(), n.cast(), n.cast(), 1, &mut b)
        } else {
            CryptUnprotectData(
                &a,
                std::ptr::null_mut(),
                n.cast(),
                n.cast(),
                n.cast(),
                1,
                &mut b,
            )
        };
        if ok == 0 {
            return Err("Windows DPAPI: failed to access key".into());
        }
        let v = std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec();
        LocalFree(b.pbData as _);
        Ok(v)
    }
}
pub fn save(p: &Path, b: &[u8]) -> R<()> {
    let tmp = p.with_extension(format!("{}.tmp", uid()));
    fs::write(&tmp, b).map_err(err)?;
    let wide = |x: &Path| {
        x.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if unsafe { MoveFileExW(wide(&tmp).as_ptr(), wide(p).as_ptr(), 9) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}
pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join(".codex")
}
fn cat() -> PathBuf {
    dir().join("litecodexgateway-model-catalog.json")
}
fn config() -> PathBuf {
    dir().join("config.toml")
}
fn doc() -> R<DocumentMut> {
    let s = match fs::read_to_string(config()) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(err(e)),
    };
    s.trim_start_matches('\u{feff}')
        .parse()
        .map_err(|_| "config.toml 无法解析，已停止写入".into())
}
const MCP: &str = "litecodex_images";
fn image_url(s: &V) -> String {
    format!(
        "http://127.0.0.1:{}/mcp/images/{}",
        s["port"],
        *images::TOKEN
    )
}
fn server(d: &DocumentMut) -> Option<&Item> {
    d.get("mcp_servers").and_then(|x| x.get(MCP))
}
pub fn image_attached() -> bool {
    let s = state();
    images::enabled(&s)
        && snapshot().exists()
        && doc().is_ok_and(|d| {
            owned(&d, &s)
                && server(&d).and_then(|x| x.get("url")).and_then(Item::as_str)
                    == Some(image_url(&s).as_str())
        })
}
const ID: &str = "litecodexgateway";
fn models(s: &V) -> R<V> {
    let data: V = serde_json::from_str(include_str!("../templates.json")).map_err(err)?;
    let t = arr(&data["models"]);
    let mut out = vec![];
    let p = active(s)?;
    let mut merged = arr(&p["models"]).to_vec();
    for id in luna::MODELS {
        if luna::selected(s, id) && !merged.iter().any(|a| a["on"] == true && alias(a, s) == id) {
            merged.push(json!({"id":id,"on":true}));
        }
    }
    for a in merged
        .iter()
        .filter(|a| a["on"] == true && a["image"] != true && !images::image_id(text(&a["id"])))
    {
        let id = alias(a, s);
        if id.is_empty() || out.iter().any(|x: &V| x["slug"] == id) {
            return Err("模型名为空或重复".into());
        }
        let raw = text(&a["id"]);
        let mut m = t
            .iter()
            .find(|x| x["slug"] == if is_review(raw) { REVIEW } else { raw })
            .unwrap_or_else(|| {
                if raw.to_lowercase().contains("gpt-") {
                    &t[9]
                } else {
                    &t[13]
                }
            })
            .clone();
        fn sub(x: &mut V, id: &str) {
            match x {
                V::String(v) => *v = v.replace("{Model}", id),
                V::Array(v) => v.iter_mut().for_each(|y| sub(y, id)),
                V::Object(v) => v.values_mut().for_each(|y| sub(y, id)),
                _ => (),
            }
        }
        sub(&mut m, id);
        m["slug"] = json!(id);
        m["display_name"] = if text(&a["display"]).is_empty() {
            json!(id)
        } else {
            a["display"].clone()
        };
        m["priority"] = json!(out.len());
        if is_review(raw) {
            m["visibility"] = json!("hide");
            out.push(m);
            continue;
        }
        m["visibility"] = json!("list");
        if a["context"].as_u64().unwrap_or(0) > 0 {
            m["context_window"] = a["context"].clone();
            m["max_context_window"] = a["context"].clone()
        }
        if !text(&a["prompt"]).is_empty() {
            let q = a["prompt"].as_str().unwrap().replace("{Model}", id);
            if m["model_messages"].is_object() {
                m["model_messages"]["instructions_template"] = json!(q)
            } else {
                m["base_instructions"] = json!(q)
            }
        }
        out.push(m)
    }
    if !out.iter().any(|m| m["visibility"] == "list") {
        return Err("请先启用至少一个文本模型，图片模型通过工具调用".into());
    }
    Ok(json!({"models":out}))
}
fn snapshot() -> PathBuf {
    dir().join("litecodexgateway-original.json")
}
fn owned(d: &DocumentMut, s: &V) -> bool {
    d.get("model_provider").and_then(Item::as_str) == Some(ID)
        && d.get("model_catalog_json").and_then(Item::as_str) == cat().to_str()
        && d.get("model_providers")
            .and_then(|x| x.get(ID))
            .and_then(|x| x.get("base_url"))
            .and_then(Item::as_str)
            == Some(&format!("http://127.0.0.1:{}/v1", s["port"]))
}
fn endpoint<'a>(d: &'a DocumentMut, k: &str) -> Option<&'a str> {
    d.get("model_providers")?.get(k)?.get("base_url")?.as_str()
}
fn local(port: &V) -> String {
    format!("http://127.0.0.1:{port}/v1")
}
const LEGACY: &str = "lumoswitch";
const PREVIOUS: &str = "http://127.0.0.1:7375/v1";
pub fn route_info() -> V {
    let Ok(d) = doc() else {
        return json!({"provider":"?"});
    };
    let provider = d
        .get("model_provider")
        .and_then(Item::as_str)
        .unwrap_or("openai");
    let port = |k: &str| {
        endpoint(&d, k)
            .and_then(|u| reqwest::Url::parse(u).ok())
            .filter(|u| matches!(u.host_str(), Some("localhost" | "127.0.0.1")))
            .and_then(|u| u.port())
    };
    json!({"provider":provider,"port":port(provider),"legacy":port(LEGACY),"model":d.get("model").and_then(Item::as_str)})
}
pub fn status(s: &V) -> String {
    if !snapshot().exists() {
        return "off".into();
    }
    if doc().is_ok_and(|d| {
        owned(&d, s)
            && (s["legacyRoute"] != true
                || endpoint(&d, LEGACY) == Some(local(&s["port"]).as_str()))
    }) && fs::read(cat()).ok() == fs::read(store("expected.json")).ok()
        && cat().exists()
    {
        "on"
    } else {
        "changed"
    }
    .into()
}
pub fn sync(old: &V, s: &V, action: &str) -> R<bool> {
    let state = status(old);
    if state == "off" && action != "attach" {
        return Ok(false);
    }
    if state == "changed" && action != "attach" {
        if old["legacyRoute"] != s["legacyRoute"] {
            return Err("请先重新接管 Codex".into());
        }
        if action == "detach" {
            return Err("配置已被外部修改，请先重新接管".into());
        }
        return Ok(false);
    }
    fs::create_dir_all(dir()).map_err(err)?;
    let mut d = doc()?;
    let before = d.to_string();
    let keys = ["model", "model_provider", "model_catalog_json"];
    let old_target = local(&old["port"]);
    let next_target = local(&s["port"]);
    let enable = action != "detach" && s["legacyRoute"] == true;
    if enable && endpoint(&d, LEGACY) != Some(next_target.as_str()) {
        if !matches!(endpoint(&d,LEGACY),Some(x) if x==PREVIOUS||old["legacyRoute"]==true&&x==old_target)
        {
            return Err("旧提供商地址不是预期的 7375，未改写。".into());
        }
        d["model_providers"][LEGACY]["base_url"] = value(next_target);
    } else if !enable
        && old["legacyRoute"] == true
        && endpoint(&d, LEGACY) == Some(old_target.as_str())
    {
        d["model_providers"][LEGACY]["base_url"] = value(PREVIOUS);
    }
    if let Some(t) = server(&d) {
        if t.get("url").and_then(Item::as_str) != Some(image_url(old).as_str()) {
            return Err("已有同名图片工具或地址被修改，已停止写入".into());
        }
    }
    if action == "detach" || !images::enabled(s) {
        if let Some(t) = d.get_mut("mcp_servers").and_then(Item::as_table_mut) {
            t.remove(MCP);
        }
    } else if server(&d).is_none() || old["port"] != s["port"] {
        if images::TOKEN.is_empty() {
            return Err("无法保存图片工具标识".into());
        }
        if d.get("mcp_servers").is_none() {
            let mut t = Table::new();
            t.set_implicit(true);
            d["mcp_servers"] = Item::Table(t);
        }
        if !d["mcp_servers"].is_table() {
            return Err("mcp_servers must be a table".into());
        }
        let mut t = Table::new();
        t["url"] = value(image_url(s));
        t["tool_timeout_sec"] = value(3700i64);
        t["enabled"] = value(true);
        d["mcp_servers"][MCP] = Item::Table(t);
    }
    if action == "detach" {
        let orig: V = serde_json::from_slice(&fs::read(snapshot()).map_err(err)?).map_err(err)?;
        for k in keys {
            if let Some(v) = orig[k].as_str() {
                d[k] = value(v)
            } else {
                d.remove(k);
            }
        }
        if let Some(t) = d["model_providers"].as_table_mut() {
            t.remove(ID);
        }
        save(&config(), d.to_string().as_bytes())?;
        fs::remove_file(snapshot()).map_err(err)?;
        return Ok(true);
    }
    let m = models(s)?;
    let b = serde_json::to_vec_pretty(&m).map_err(err)?;
    let changed = fs::read(cat()).ok().as_ref() != Some(&b);
    if state == "off" && d.get("model_providers").and_then(|v| v.get(ID)).is_some() {
        return Err("同名提供商已存在".into());
    }
    if !owned(&d, s) && action != "attach" && old["port"] == s["port"] {
        return Err("配置发生变化".into());
    }
    if !snapshot().exists() {
        let mut o = json!({});
        for k in keys {
            o[k] = json!(d.get(k).and_then(Item::as_str))
        }
        save(&snapshot(), o.to_string().as_bytes())?
    }
    if changed {
        save(&cat(), &b)?
    }
    if changed || action == "attach" {
        save(&store("expected.json"), &b)?
    }
    if !owned(&d, s) {
        if d.get("model_providers").is_none() {
            let mut providers = Table::new();
            providers.set_implicit(true);
            d["model_providers"] = Item::Table(providers)
        }
        d["model_provider"] = value(ID);
        d["model_catalog_json"] = value(cat().to_string_lossy().as_ref());
        let mut t = Table::new();
        t["name"] = value("LiteCodexGateway");
        t["base_url"] = value(format!("http://127.0.0.1:{}/v1", s["port"]));
        t["wire_api"] = value("responses");
        t["requires_openai_auth"] = value(false);
        d["model_providers"][ID] = Item::Table(t)
    }
    if changed || action == "attach" {
        let current = d.get("model").and_then(Item::as_str).unwrap_or("");
        if !arr(&m["models"])
            .iter()
            .any(|v| v["slug"] == current && v["visibility"] == "list")
        {
            let first = arr(&m["models"])
                .iter()
                .find(|v| v["visibility"] == "list")
                .ok_or("请启用一个聊天模型")?;
            d["model"] = value(text(&first["slug"]))
        }
    }
    if d.to_string() != before {
        save(&config(), d.to_string().as_bytes())?;
        return Ok(true);
    }
    Ok(changed)
}
