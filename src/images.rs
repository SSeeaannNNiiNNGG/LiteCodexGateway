use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::StreamExt;
const LIMIT: usize = 32 * 1024 * 1024;
pub fn image_id(id: &str) -> bool {
    id.to_ascii_lowercase()
        .split('/')
        .last()
        .unwrap_or("")
        .starts_with("gpt-image-")
}
pub fn enabled(s: &V) -> bool {
    arr(&s["providers"])
        .iter()
        .any(|p| p["imageMode"] == "mcp" && !text(&p["imageModel"]).is_empty())
}
pub fn route(s: &V) -> R<(&V, &str)> {
    let a = active(s)?;
    let id = text(&a["imageProvider"]);
    let p = if id.is_empty() {
        a
    } else {
        arr(&s["providers"])
            .iter()
            .find(|x| x["id"] == id)
            .ok_or("Selected image provider was removed")?
    };
    let m = text(&a["imageModel"]);
    if m.is_empty()
        || !arr(&p["models"])
            .iter()
            .any(|x| x["id"] == m && x["on"] == true && (x["image"] == true || image_id(m)))
    {
        return Err("请在当前文本磁贴中指定图片提供商和已启用的图片模型".into());
    }
    Ok((p, m))
}
fn kind(b: &[u8]) -> R<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("png")
    } else if b.starts_with(&[255, 216, 255]) {
        Ok("jpeg")
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        Ok("webp")
    } else {
        Err("Expected PNG, JPEG or WebP".into())
    }
}
async fn bounded(r: reqwest::Response, max: usize) -> R<Vec<u8>> {
    if !r.status().is_success() {
        return Err(format!("Images API HTTP {}", r.status()));
    }
    let mut buf = Vec::new();
    let mut st = r.bytes_stream();
    while let Some(bytes) = st.next().await {
        let bytes = bytes.map_err(|_| "Image transfer interrupted")?;
        if buf.len() + bytes.len() > max {
            return Err("Image exceeds limit".into());
        }
        buf.extend_from_slice(&bytes)
    }
    Ok(buf)
}
fn reference(v: &V) -> R<Vec<u8>> {
    let x = text(v);
    let bytes = if x.starts_with("data:image/") {
        STANDARD
            .decode(x.split_once(";base64,").ok_or("Invalid image data")?.1)
            .map_err(|_| "Invalid Base64")?
    } else {
        let path = Path::new(x);
        if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
            || !path.is_absolute()
            || x[2..].contains(':')
            || !matches!(
                path.extension()
                    .and_then(|x| x.to_str())
                    .unwrap_or("")
                    .to_lowercase()
                    .as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        {
            return Err("Use an absolute local PNG, JPEG or WebP path".into());
        }
        let meta = fs::metadata(path).map_err(err)?;
        if !meta.is_file() || meta.len() > LIMIT as u64 {
            return Err("Invalid image size".into());
        }
        fs::read(path).map_err(err)?
    };
    kind(&bytes)?;
    Ok(bytes)
}
pub async fn generate(p: &V, m: &str, args: &V, timeout: u64) -> R<(Vec<u8>, V)> {
    let prompt = text(&args["prompt"]).trim();
    if prompt.is_empty() {
        return Err("Missing prompt".into());
    }
    let mut body = json!({"model":m,"prompt":prompt,"n":1});
    for k in ["size", "quality", "background", "output_format"] {
        if let Some(v) = args[k].as_str() {
            body[k] = json!(v)
        }
    }
    let refs = arr(&args["references"]);
    if refs.len() > 4 {
        return Err("At most four images".into());
    }
    let endpoint = if refs.is_empty() {
        "generations"
    } else {
        "edits"
    };
    let mut q = gateway::CLIENT
        .post(format!("{}/images/{endpoint}", gateway::base(p)?))
        .timeout(Duration::from_secs(timeout));
    if p["secret"].is_array() {
        let k: Vec<u8> = serde_json::from_value(p["secret"].clone()).map_err(err)?;
        q = q.bearer_auth(String::from_utf8(settings::crypt(&k, false)?).map_err(err)?)
    }
    if refs.is_empty() {
        q = q.json(&body)
    } else {
        let boundary = uid();
        let mut buf = Vec::new();
        for (k, v) in body.as_object().unwrap() {
            buf.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{}\r\n",
                    v.as_str().unwrap_or("1")
                )
                .as_bytes(),
            )
        }
        for (i, r) in refs.iter().enumerate() {
            let data = reference(r)?;
            if buf.len() + data.len() > LIMIT {
                return Err("References exceed 32 MiB".into());
            }
            let ext = kind(&data)?;
            let key = if refs.len() == 1 { "image" } else { "image[]" };
            buf.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"; filename=\"ref{i}.{ext}\"\r\nContent-Type: image/{ext}\r\n\r\n").as_bytes());
            buf.extend(data);
            buf.extend_from_slice(b"\r\n")
        }
        buf.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        q = q
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(buf)
    }
    let r = q.send().await.map_err(|e| e.without_url().to_string())?;
    let raw = bounded(r, 48 * 1024 * 1024).await?;
    let v: V = serde_json::from_slice(&raw).map_err(|_| "Images API returned invalid JSON")?;
    let d = &v["data"][0];
    let bytes = if let Some(s) = d["b64_json"].as_str() {
        STANDARD
            .decode(s.rsplit_once(";base64,").map(|x| x.1).unwrap_or(s))
            .map_err(|_| "Invalid Base64")?
    } else {
        let url = reqwest::Url::parse(text(&d["url"])).map_err(|_| "Missing image data")?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.host_str() == Some("localhost")
        {
            return Err("Invalid result URL".into());
        }
        let host = url.host_str().ok_or("Missing host")?;
        let mut ips = tokio::net::lookup_host((host, url.port_or_known_default().unwrap_or(443)))
            .await
            .map_err(err)?;
        let addr=ips.find(|a|matches!(a.ip(),std::net::IpAddr::V4(ip) if !ip.is_private()&&!ip.is_loopback()&&!ip.is_unspecified()&&!ip.is_link_local()&&!ip.is_multicast()&&ip.octets()[0]!=0&&ip.octets()[0]<224&&!(ip.octets()[0]==100&&(64..128).contains(&ip.octets()[1])))).ok_or("Expected a public HTTPS image host")?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .resolve(host, addr)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(err)?;
        bounded(
            client
                .get(url.clone())
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?,
            LIMIT,
        )
        .await?
    };
    if bytes.len() > LIMIT {
        return Err("Result exceeds 32 MiB".into());
    }
    kind(&bytes)?;
    Ok((bytes, v["usage"].clone()))
}
pub async fn execute(p: &V, m: &str, args: &V, timeout: u64) -> R<V> {
    let start = Instant::now();
    let res = generate(p, m, args, timeout).await;
    let (bytes, usage) = match res {
        Ok(v) => v,
        Err(e) => {
            gateway::record(p, m, 502, start, &V::Null);
            return Err(e);
        }
    };
    gateway::record(p, m, 200, start, &usage);
    let ext = kind(&bytes)?;
    let folder = store("Images");
    fs::create_dir_all(&folder).map_err(err)?;
    let path = folder.join(format!("{}.{}", uid(), ext));
    settings::save(&path, &bytes)?;
    let mut result = vec![
        json!({"type":"text","text":format!("Generated with {m}. Saved to {}. Show this file inline using its absolute path.",path.display())}),
    ];
    if bytes.len() < 2_500_000 {
        result.push(json!({"type":"image","data":STANDARD.encode(&bytes),"mimeType":format!("image/{ext}")}))
    }
    Ok(json!({"content":result,"isError":false}))
}
pub static TOKEN: LazyLock<String> = LazyLock::new(|| {
    let path = store("image-tool-id");
    if let Ok(id) = fs::read_to_string(&path) {
        if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return id;
        }
    }
    let id = uid();
    if settings::save(&path, id.as_bytes()).is_err() {
        return String::new();
    }
    id
});
pub async fn mcp(
    axum::extract::Path(token): axum::extract::Path<String>,
    h: HeaderMap,
    Json(v): Json<V>,
) -> Response {
    if token != *TOKEN || !gateway::valid(&h) || !settings::image_attached() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = &v["id"];
    if v.get("id").is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    let s = state();
    let result = match text(&v["method"]) {
        "initialize" => {
            let version = match text(&v["params"]["protocolVersion"]) {
                x @ ("2025-03-26" | "2025-06-18" | "2025-11-25") => x,
                _ => "2025-06-18",
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"LiteCodexGateway","version":"2.0.1"},"instructions":"When the user asks to generate or edit an image with LiteCodexGateway, use image_generation. Only pass references explicitly provided by the user for this edit."})
        }
        "ping" => json!({}),
        "tools/list" => {
            json!({"tools":[{"name":"image_generation","description":"Generate an image using the selected LiteCodexGateway image model, or edit user-provided reference images. Sends prompt and specified images to the configured provider. Returns the local output path. One billable image per call.","inputSchema":{"type":"object","required":["prompt"],"additionalProperties":false,"properties":{"prompt":{"type":"string"},"references":{"type":"array","maxItems":4,"items":{"type":"string"},"description":"Absolute Windows paths to local PNG/JPEG/WebP images explicitly supplied for editing, or image data URIs"},"size":{"type":"string"},"quality":{"enum":["auto","low","medium","high"],"type":"string"},"background":{"type":"string","enum":["transparent","opaque","auto"]},"output_format":{"type":"string","enum":["png","jpeg","webp"]}}}}]})
        }
        "tools/call" if v["params"]["name"] == "image_generation" => {
            let r = match route(&s) {
                Ok(_) if active(&s).is_ok_and(|p| p["imageMode"] != "mcp") => {
                    Err("MCP disabled on this tile".into())
                }
                Ok((p, m)) => {
                    execute(
                        p,
                        m,
                        &v["params"]["arguments"],
                        s["timeout"].as_u64().unwrap_or(180).clamp(5, 3600),
                    )
                    .await
                }
                Err(e) => Err(e),
            };
            r.unwrap_or_else(|e| json!({"content":[{"type":"text","text":e}],"isError":true}))
        }
        _ => return Json(
            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
        )
        .into_response(),
    };
    Json(json!({"jsonrpc":"2.0","id":id,"result":result})).into_response()
}
