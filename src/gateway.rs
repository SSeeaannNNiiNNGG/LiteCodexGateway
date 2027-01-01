use super::*;
use axum::{
    body::Body,
    extract::DefaultBodyLimit,
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::StreamExt;
pub static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .build()
        .unwrap()
});
static STOP: Mutex<Option<tokio::sync::oneshot::Sender<()>>> = Mutex::new(None);
pub fn serve(l: std::net::TcpListener) {
    let port = l.local_addr().unwrap().port();
    l.set_nonblocking(true).unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    *STOP.lock().unwrap() = Some(tx);
    *ONLINE.lock().unwrap() = port;
    tauri::async_runtime::spawn(async move {
        let r = Router::new()
            .route("/v1/responses", post(proxy))
            .route("/v1/models", get(list))
            .route("/mcp/images/{token}", post(images::mcp))
            .layer(DefaultBodyLimit::max(64 * 1024 * 1024));
        let _ = axum::serve(tokio::net::TcpListener::from_std(l).unwrap(), r)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await;
    });
}
pub fn base(p: &V) -> R<String> {
    let raw = text(&p["url"]).trim_end_matches('/');
    let u = reqwest::Url::parse(raw).map_err(err)?;
    if !(u.scheme() == "https"
        || u.scheme() == "http"
            && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        || u.query().is_some()
        || u.fragment().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err("请使用 HTTPS API 根地址或本机 HTTP 地址".into());
    }
    Ok(if u.path() == "/" {
        format!("{raw}/v1")
    } else {
        raw.into()
    })
}
fn request(p: &V, proto: &str, b: Option<&V>, timeout: u64) -> R<reqwest::RequestBuilder> {
    let path = if b.is_none() {
        "models"
    } else {
        match proto {
            "chat" => "chat/completions",
            "anthropic" => "messages",
            _ => "responses",
        }
    };
    let url = format!("{}/{path}", base(p)?);
    let mut q = if let Some(body) = b {
        CLIENT.post(url).json(&wire::convert(body, proto))
    } else {
        CLIENT.get(url)
    }
    .timeout(Duration::from_secs(timeout));
    if proto == "anthropic" {
        q = q.header("anthropic-version", "2023-06-01")
    }
    if p["secret"].is_array() {
        let k = String::from_utf8(settings::crypt(
            &serde_json::from_value::<Vec<u8>>(p["secret"].clone()).map_err(err)?,
            false,
        )?)
        .map_err(err)?;
        q = if proto == "anthropic" {
            q.header("x-api-key", k)
        } else {
            q.bearer_auth(k)
        }
    }
    Ok(q)
}
fn protocols<'a>(p: &'a V, model: &str) -> Vec<&'a str> {
    if is_review(model) {
        return vec!["responses"];
    }
    if p["imageMode"] == "direct" && !text(&p["imageModel"]).is_empty() && !model.is_empty() {
        return vec!["responses"];
    }
    match text(&p["proto"]) {
        "" | "auto" => {
            if model.contains("claude") || text(&p["url"]).contains("anthropic.com") {
                vec!["anthropic", "responses", "chat"]
            } else {
                vec!["responses", "chat", "anthropic"]
            }
        }
        k => vec![k],
    }
}
async fn send(
    p: &V,
    b: Option<&V>,
    secs: u64,
) -> Result<(reqwest::Response, String), (u16, String)> {
    let mut last = (502, "No protocol".to_owned());
    for k in protocols(p, b.map(|v| text(&v["model"])).unwrap_or("")) {
        let q = request(p, k, b, secs).map_err(|e| (400, e))?;
        let r = q.send().await.map_err(|e| {
            (
                if e.is_timeout() { 504 } else { 502 },
                e.without_url().to_string(),
            )
        })?;
        let code = r.status().as_u16();
        if r.status().is_success() {
            return Ok((r, k.into()));
        }
        last = (code, format!("HTTP {code} · {k}"));
        if !matches!(code, 400 | 404 | 405 | 415 | 422 | 501) && !(b.is_none() && code == 401) {
            break;
        }
    }
    Err(last)
}
pub async fn probe(p: &V, model: &str) -> R<V> {
    let start = Instant::now();
    let b = json!({"model":model,"input":"Reply OK","max_output_tokens":32,"stream":false,"store":false});
    let (r, k) = send(p, if model.is_empty() { None } else { Some(&b) }, 45)
        .await
        .map_err(|e| e.1)?;
    let v = r.json::<V>().await.map_err(err)?;
    if !v["error"].is_null() {
        return Err("API error".into());
    }
    let ids: Vec<_> = arr(&v["data"])
        .iter()
        .filter_map(|x| x["id"].as_str())
        .collect();
    if model.is_empty() && ids.is_empty() {
        return Err("No models returned".into());
    }
    if !model.is_empty()
        && v["output"].is_null()
        && v["content"].is_null()
        && v["choices"].is_null()
    {
        return Err("Invalid response".into());
    }
    if !model.is_empty() {
        record_detail(
            p,
            model,
            200,
            start,
            &v["usage"],
            model,
            text(&v["model"]),
            "probe",
        )
    }
    Ok(json!({"ids":ids,"ms":start.elapsed().as_millis(),"proto":k}))
}
pub fn valid(h: &HeaderMap) -> bool {
    !h.contains_key("origin")
        && h.get("host")
            .and_then(|x| x.to_str().ok())
            .is_some_and(|x| x == format!("127.0.0.1:{}", *ONLINE.lock().unwrap()))
}
async fn list(h: HeaderMap) -> Response {
    if !valid(&h) {
        return bad(403, "Local only");
    }
    let s = state();
    let mut ids = vec![];
    if let Ok(p) = active(&s) {
        for a in arr(&p["models"]) {
            if a["on"] == true && a["image"] != true && !images::image_id(text(&a["id"])) {
                ids.push(json!({"id":alias(a,&s),"object":"model","owned_by":"LiteCodexGateway"}))
            }
        }
    }
    for id in luna::MODELS {
        if luna::selected(&s, id) && !ids.iter().any(|a| a["id"] == id) {
            ids.push(json!({"id":id,"object":"model","owned_by":"ChatGPT Free"}));
        }
    }
    Json(json!({"object":"list","data":ids})).into_response()
}
pub fn bad(code: u16, msg: &str) -> Response {
    (
        axum::http::StatusCode::from_u16(code).unwrap(),
        Json(json!({"error":{"message":msg,"type":"gateway_error"}})),
    )
        .into_response()
}
async fn proxy(h: HeaderMap, Json(mut b): Json<V>) -> Response {
    if !valid(&h) {
        return bad(403, "Local only");
    }
    let s = state();
    let Ok(first) = active(&s) else {
        return bad(503, "No provider");
    };
    if is_review(text(&b["model"])) {
        b["model"] = json!(REVIEW);
        return forward(&s, first, b).await;
    }
    if first["imageMode"] == "direct"
        && !text(&first["imageModel"]).is_empty()
        && (!text(&first["imageProvider"]).is_empty() || images::route(&s).is_err())
    {
        return bad(
            400,
            "Direct mode requires an enabled image model on this provider",
        );
    }
    let controls = native::prepare(&mut b, &s);
    let id = text(&b["model"]).to_owned();
    let response = if luna::selected(&s, &id) {
        let time = Instant::now();
        match luna::route(&b, &s).await {
            Ok(r) => r,
            Err(e) => {
                record(
                    &json!({"id":"official-free","name":"ChatGPT Free"}),
                    &id,
                    503,
                    time,
                    &V::Null,
                );
                if s["paidFallback"] == true
                    && arr(&first["models"])
                        .iter()
                        .any(|a| a["on"] == true && text(&a["id"]) == id && alias(a, &s) == id)
                {
                    forward(&s, first, b).await
                } else {
                    return bad(503, &format!("{e} · 未转发至付费 API / No paid fallback"));
                }
            }
        }
    } else {
        forward(&s, first, b).await
    };
    match controls {
        Some(c) => native::wrap(response, s, c).await,
        None => response,
    }
}
async fn forward(s: &V, first: &V, mut b: V) -> Response {
    // Prefer the configured MCP function only if Codex actually offered it.
    if !is_review(text(&b["model"]))
        && first["imageMode"] == "mcp"
        && !text(&first["imageModel"]).is_empty()
        && settings::image_attached()
    {
        let has_image_tool = arr(&b["tools"]).iter().any(|t| {
            t["type"] == "function"
                && text(&t["name"]).contains("litecodex_images")
                && text(&t["name"]).ends_with("image_generation")
        });
        if has_image_tool && b["tool_choice"]["type"] != "image_generation" {
            if let Some(tools) = b["tools"].as_array_mut() {
                tools.retain(|t| t["type"] != "image_generation");
            }
        }
    }
    let model = text(&b["model"]).to_owned();
    let mut ps = vec![first];
    if let Some(q) = arr(&s["providers"])
        .iter()
        .find(|p| p["id"] == first["fallback"] && p["id"] != first["id"])
    {
        if !is_review(&model)
            && (first["imageMode"] != "direct" || text(&first["imageModel"]).is_empty())
        {
            ps.push(q)
        }
    }
    let mut last = (404, "Model not enabled".to_string());
    for p in ps {
        let Some(a) = arr(&p["models"]).iter().find(|a| {
            a["on"] == true
                && a["image"] != true
                && !images::image_id(text(&a["id"]))
                && alias(a, &s) == model
        }) else {
            if p == first {
                return bad(404, "Model not enabled");
            }
            continue;
        };
        let raw = text(&a["id"]);
        let mut tracked = p.clone();
        tracked["_requested"] = json!(model);
        tracked["_kind"] = json!(if is_review(raw) {
            "review"
        } else if luna::selected(s, &model) {
            "fallback"
        } else if p != first {
            "backup"
        } else {
            "api"
        });
        let p = &tracked;
        b["model"] = json!(raw);
        let start = Instant::now();
        for attempt in 0..=s["retry"].as_u64().unwrap_or(0).min(3) {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(450 * attempt)).await
            }
            match send(
                p,
                Some(&b),
                s["timeout"].as_u64().unwrap_or(180).clamp(5, 3600),
            )
            .await
            {
                Err(e) => {
                    last = e;
                    if last.0 < 500 {
                        break;
                    }
                }
                Ok((r, k)) => {
                    let stream = b["stream"] == true;
                    if stream
                        && k != "responses"
                        && r.headers()
                            .get("content-type")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .contains("text/event-stream")
                    {
                        let mut src = r.bytes_stream();
                        let p = p.clone();
                        let id = raw.to_owned();
                        let mut bridge = bridge::Bridge::new(&model);
                        let st = async_stream::stream! {let mut buf=vec![];while let Some(Ok(chunk))=src.next().await{buf.extend_from_slice(&chunk);if buf.len()>16777216{break}while let Some(j)=buf.iter().position(|x|*x==10){let line:Vec<u8>=buf.drain(..=j).collect();if let Some(d)=line.strip_prefix(b"data:"){let piece=bridge.line(d);if bridge.done{record(&p,&id,if bridge.failed{502}else{200},start,&bridge.usage)}if !piece.is_empty(){yield Ok::<_,std::io::Error>(piece)}if bridge.done{return}}}}
                        let tail=bridge.finish(false);record(&p,&id,502,start,&bridge.usage);yield Ok(tail)};
                        return Response::builder()
                            .header("content-type", "text/event-stream")
                            .header("cache-control", "no-cache")
                            .body(Body::from_stream(st))
                            .unwrap();
                    }
                    if k == "responses"
                        && r.headers()
                            .get("content-type")
                            .and_then(|x| x.to_str().ok())
                            .unwrap_or("")
                            .contains("text/event-stream")
                    {
                        let mut src = r.bytes_stream();
                        let p = p.clone();
                        let id = raw.to_owned();
                        let st = async_stream::stream! {
                        let mut buf=Vec::new();let mut recorded=false;let mut returned=String::new();let mut usage=V::Null;
                        while let Some(chunk)=src.next().await{match chunk{Ok(bytes)=>{
                         buf.extend_from_slice(&bytes);
                         while let Some(i)=buf.iter().position(|x|*x==10){let ln:Vec<_>=buf.drain(..=i).collect();if let Some(d)=ln.strip_prefix(b"data:"){if let Ok(v)=serde_json::from_slice::<V>(d){
                          if let Some(m)=v["response"]["model"].as_str(){returned=m.to_owned()}
                          if v["response"]["usage"].is_object(){usage=v["response"]["usage"].clone()}
                          if !recorded && matches!(text(&v["type"]),"response.completed"|"response.incomplete"|"response.failed"|"error"){
                            let code=if matches!(text(&v["type"]),"response.failed"|"error"){502}else{200};
                            record_detail(&p,&id,code,start,&usage,text(&p["_requested"]),&returned,text(&p["_kind"]));recorded=true;
                          }
                         }}}
                         yield Ok::<_,std::io::Error>(bytes)
                        },Err(e)=>{if !recorded{record(&p,&id,502,start,&usage);recorded=true}yield Err(std::io::Error::other(e));break}}}
                        if !recorded{record(&p,&id,502,start,&usage)}
                        };
                        return Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(Body::from_stream(st))
                            .unwrap();
                    }
                    let Ok(v) = r.json::<V>().await else {
                        last = (502, "Invalid JSON".into());
                        break;
                    };
                    if !v["error"].is_null() {
                        last = (502, "API error".into());
                        break;
                    }
                    let out = if k == "responses" {
                        if stream {
                            let mut initial = v.clone();
                            initial["status"] = json!("in_progress");
                            initial["output"] = json!([]);
                            let mut frames = String::new();
                            let mut seq = 0;
                            let mut emit = |kind: &str, mut data: V| {
                                data["sequence_number"] = json!(seq);
                                seq += 1;
                                data["type"] = json!(kind);
                                frames += &format!("event: {kind}\ndata: {data}\n\n")
                            };
                            emit("response.created", json!({"response":initial}));
                            for (idx, item) in arr(&v["output"]).iter().enumerate() {
                                emit(
                                    "response.output_item.added",
                                    json!({"item":item,"output_index":idx}),
                                );
                                for (j, part) in arr(&item["content"]).iter().enumerate() {
                                    if part["type"] == "output_text" {
                                        emit(
                                            "response.output_text.delta",
                                            json!({"item_id":item["id"],"output_index":idx,"content_index":j,"delta":part["text"]}),
                                        )
                                    }
                                }
                                emit(
                                    "response.output_item.done",
                                    json!({"item":item,"output_index":idx}),
                                )
                            }
                            emit(
                                if v["status"] == "incomplete" {
                                    "response.incomplete"
                                } else {
                                    "response.completed"
                                },
                                json!({"response":v}),
                            );
                            frames
                        } else {
                            v.to_string()
                        }
                    } else {
                        match wire::response(&v, &model, stream) {
                            Ok(x) => x,
                            Err(e) => {
                                last = (502, e);
                                break;
                            }
                        }
                    };
                    record_detail(
                        p,
                        raw,
                        200,
                        start,
                        &v["usage"],
                        &model,
                        text(&v["model"]),
                        text(&p["_kind"]),
                    );
                    return Response::builder()
                        .header(
                            "content-type",
                            if stream {
                                "text/event-stream"
                            } else {
                                "application/json"
                            },
                        )
                        .body(Body::from(out))
                        .unwrap();
                }
            }
        }
        record(p, raw, last.0, start, &V::Null);
        if matches!(last.0, 400 | 413 | 422) {
            break;
        }
    }
    bad(last.0, &last.1)
}
static STATS: LazyLock<Mutex<V>> =
    LazyLock::new(|| Mutex::new(load("usage.json", json!({"rows":[],"totals":{}}))));
pub fn stats() -> V {
    STATS.lock().unwrap().clone()
}
pub fn clear() {
    let mut d = STATS.lock().unwrap();
    *d = json!({"rows":[],"totals":{}});
    let _ = settings::save(&store("usage.json"), d.to_string().as_bytes());
}
pub fn record(p: &V, m: &str, code: u16, start: Instant, u: &V) {
    let kind = if p["id"] == "official-free" {
        "free"
    } else if p["_kind"].is_string() {
        text(&p["_kind"])
    } else {
        "image"
    };
    record_detail(
        p,
        m,
        code,
        start,
        u,
        p["_requested"].as_str().unwrap_or(m),
        "",
        kind,
    )
}
fn add(t: &mut V, p: &V, c: [u64; 4], missing: bool) {
    if t.is_null() {
        *t = json!({"name":p["name"],"counts":[0,0,0,0],"n":0,"missing":0})
    }
    for (i, x) in c.into_iter().enumerate() {
        t["counts"][i] = json!(t["counts"][i].as_u64().unwrap_or_default() + x)
    }
    t["n"] = json!(t["n"].as_u64().unwrap_or_default() + 1);
    if missing {
        t["missing"] = json!(t["missing"].as_u64().unwrap_or_default() + 1)
    }
}
fn record_detail(
    p: &V,
    m: &str,
    code: u16,
    start: Instant,
    u: &V,
    requested: &str,
    returned: &str,
    kind: &str,
) {
    if state()["private"] == true {
        return;
    }
    let mut d = STATS.lock().unwrap();
    let id = text(&p["id"]);
    let c = wire::counts(u);
    let missing = ![
        "input_tokens",
        "output_tokens",
        "prompt_tokens",
        "completion_tokens",
    ]
    .iter()
    .any(|k| u[*k].is_number());
    if code == 200 {
        add(&mut d["totals"][id][m], p, c, missing);
        add(&mut d["sources"][kind][id][m], p, c, missing);
    }
    let rows = d["rows"].as_array_mut().unwrap();
    rows.insert(0,json!({"time":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),"providerId":id,"name":p["name"],"model":m,"requested":requested,"returned":returned,"kind":kind,"ms":start.elapsed().as_millis(),"status":code,"counts":c,"missing":missing}));
    rows.truncate(500);
    let _ = settings::save(&store("usage.json"), d.to_string().as_bytes());
}
