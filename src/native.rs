use super::*;
use axum::{body::Body, response::Response};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::StreamExt;
const NAME: &str = "lcg_generate_image";
// Only the upstream model sees this function. Codex receives an image_generation_call.
pub fn prepare(b: &mut V, s: &V) -> Option<V> {
    let a = active(s).ok()?;
    if a["imageMode"] == "mcp"
        || text(&a["imageModel"]).is_empty()
        || b["tool_choice"] == "none"
        || !b["tools"].is_array()
    {
        return None;
    }
    if a["imageMode"] == "direct" {
        let mut found = false;
        for t in b["tools"].as_array_mut()? {
            if t["type"] == "image_generation" {
                t["model"] = a["imageModel"].clone();
                found = true;
            }
        }
        if !found {
            b["tools"]
                .as_array_mut()?
                .push(json!({"type":"image_generation","model":a["imageModel"]}));
        }
        return None;
    }
    let forced = b["tool_choice"]["type"] == "image_generation";
    if b["tool_choice"].is_object() && !forced {
        return None;
    }
    let tool = arr(&b["tools"])
        .iter()
        .find(|t| t["type"] == "image_generation")
        .cloned()
        .unwrap_or(json!({}));
    if arr(&b["tools"]).iter().any(|t| t["name"] == NAME) {
        return None;
    }
    let mut refs = vec![];
    if let Some(user) = arr(&b["input"]).iter().rev().find(|x| x["role"] == "user") {
        for part in arr(&user["content"]) {
            if part["type"] == "input_image" && text(&part["image_url"]).starts_with("data:image/")
            {
                refs.push(part["image_url"].clone())
            }
        }
    }
    let controls = json!({"defaults":tool,"refs":refs});
    let tools = b["tools"].as_array_mut()?;
    tools.retain(|t| t["type"] != "image_generation");
    tools.push(json!({"type":"function","name":NAME,"description":"Generate or edit one real image when the user explicitly asks for an image. Use this instead of any other image generator. Do not call for questions, analysis, code or text. Use edit=true only for editing or using the attached images in this user message. The gateway returns the image directly to the user.","parameters":{"type":"object","additionalProperties":false,"properties":{"prompt":{"type":"string"},"edit":{"type":"boolean"},"size":{"type":"string"},"background":{"type":"string","enum":["auto","transparent","opaque"]},"quality":{"type":"string","enum":["auto","low","medium","high"]}},"required":["prompt"]},"strict":false}));
    if forced {
        b["tool_choice"] = json!({"type":"function","name":NAME})
    }
    if let Some(input) = b["input"].as_array_mut() {
        for item in input {
            if item["type"] == "image_generation_call" {
                *item = json!({"role":"assistant","content":[{"type":"output_text","text":"Previously generated an image."}]})
            }
        }
    }
    Some(controls)
}
fn internal(it: &V) -> bool {
    it["type"] == "function_call" && it["name"] == NAME
}
async fn render(s: &V, c: &V, it: &V, id: &str) -> R<V> {
    let (p, m) = images::route(s)?;
    let args: V =
        serde_json::from_str(text(&it["arguments"])).map_err(|_| "Invalid image arguments")?;
    let mut q = json!({"prompt":args["prompt"]});
    for k in ["size", "quality", "background", "output_format"] {
        if let Some(v) = c["defaults"][k].as_str().or(args[k].as_str()) {
            if v != "auto" {
                q[k] = json!(v)
            }
        }
    }
    if args["edit"] == true || c["defaults"]["action"] == "edit" {
        if arr(&c["refs"]).is_empty() {
            return Err("请在当前消息附上要编辑的图片，再重试。".into());
        }
        q["references"] = c["refs"].clone()
    }
    let start = Instant::now();
    let result = images::generate(
        p,
        m,
        &q,
        s["timeout"].as_u64().unwrap_or(180).clamp(5, 3600),
    )
    .await;
    match result {
        Ok((bytes, u)) => {
            gateway::record(p, m, 200, start, &u);
            Ok(
                json!({"id":id,"type":"image_generation_call","status":"completed","revised_prompt":q["prompt"],"result":STANDARD.encode(bytes)}),
            )
        }
        Err(e) => {
            gateway::record(p, m, 502, start, &V::Null);
            Err(e)
        }
    }
}
fn event(seq: &mut u64, mut v: V) -> String {
    v["sequence_number"] = json!(*seq);
    *seq += 1;
    format!("event: {}\ndata: {v}\n\n", text(&v["type"]))
}
fn progress(seq: &mut u64, j: usize, id: &str) -> String {
    let mut out = event(
        seq,
        json!({"type":"response.output_item.added","output_index":j,"item":{"type":"image_generation_call","id":id,"status":"in_progress","result":""}}),
    );
    for k in ["in_progress", "generating"] {
        out += &event(
            seq,
            json!({"type":format!("response.image_generation_call.{k}"),"item_id":id,"output_index":j}),
        )
    }
    out
}
pub async fn wrap(response: Response, s: V, c: V) -> Response {
    if !response.status().is_success() {
        return response;
    }
    let stream = response
        .headers()
        .get("content-type")
        .and_then(|x| x.to_str().ok())
        .is_some_and(|t| t.contains("text/event-stream"));
    if !stream {
        let Ok(b) = axum::body::to_bytes(response.into_body(), 128 * 1024 * 1024).await else {
            return gateway::bad(502, "Image response too large");
        };
        let Ok(mut v) = serde_json::from_slice::<V>(&b) else {
            return gateway::bad(502, "Invalid upstream response");
        };
        if let Some(items) = v["output"].as_array_mut() {
            for it in items.iter_mut().filter(|x| internal(x)) {
                match render(&s, &c, it, &format!("ig_{}", uid())).await {
                    Ok(item) => *it = item,
                    Err(e) => return gateway::bad(502, &e),
                }
            }
        }
        return Response::builder()
            .header("content-type", "application/json")
            .body(Body::from(v.to_string()))
            .unwrap();
    }
    let mut src = response.into_body().into_data_stream();
    let st = async_stream::stream! {
    let mut buf=vec![];let mut seq=0;let mut pending=std::collections::HashMap::<usize,(String,String)>::new();let mut done=std::collections::HashMap::<usize,V>::new();let mut head=json!({"object":"response"});
    while let Some(chunk)=src.next().await{let chunk=match chunk{Ok(x)=>x,Err(e)=>{yield Err(std::io::Error::other(e));return}};buf.extend_from_slice(&chunk);if buf.len()>100*1024*1024{yield Err(std::io::Error::other("SSE event too large"));return}
    while let Some(n)=buf.iter().position(|x|*x==10){let line:Vec<_>=buf.drain(..=n).collect();let Some(data)=line.strip_prefix(b"data:")else{continue};if data.trim_ascii()==b"[DONE]"{yield Ok("data: [DONE]\n\n".to_string());return}let Ok(mut v)=serde_json::from_slice::<V>(data)else{continue};let k=text(&v["type"]).to_owned();let j=v["output_index"].as_u64().unwrap_or_default() as usize;
    if k=="response.created"{head=v["response"].clone()}
    if k=="response.output_item.added"&&internal(&v["item"]){let id=format!("ig_{}",uid());yield Ok(progress(&mut seq,j,&id));pending.insert(j,(id,String::new()));continue}
    if k.starts_with("response.function_call_arguments."){if let Some((_,args))=pending.get_mut(&j){if k.ends_with("delta"){args.push_str(text(&v["delta"]))}else if let Some(a)=v["arguments"].as_str(){*args=a.to_owned()}continue}}
    let terminal=k=="response.completed";let mut jobs=vec![];
    if k=="response.output_item.done"&&(internal(&v["item"])||pending.contains_key(&j)){jobs.push((j,v["item"].clone()))}
    if terminal{for (idx,it) in arr(&v["response"]["output"]).iter().enumerate(){if internal(it)&&!done.contains_key(&idx){jobs.push((idx,it.clone()))}}}
    let replaced=!jobs.is_empty();for(idx,mut it)in jobs{if done.contains_key(&idx){continue}let (id,args)=if let Some(x)=pending.remove(&idx){x}else{let id=format!("ig_{}",uid());yield Ok(progress(&mut seq,idx,&id));(id,String::new())};if text(&it["arguments"]).is_empty(){it["arguments"]=json!(args)}
    let job=render(&s,&c,&it,&id);tokio::pin!(job);let result=loop{tokio::select!{res=&mut job=>break res,_=tokio::time::sleep(Duration::from_secs(12))=>yield Ok(": generating image\n\n".to_owned())}};
    match result{Ok(item)=>{yield Ok(event(&mut seq,json!({"type":"response.image_generation_call.completed","output_index":idx,"item_id":id})));yield Ok(event(&mut seq,json!({"type":"response.output_item.done","output_index":idx,"item":item})));done.insert(idx,item);},Err(e)=>{head["status"]=json!("failed");head["error"]=json!({"code":"image_generation_failed","message":e});yield Ok(event(&mut seq,json!({"type":"response.failed","response":head})));return}}}
    if replaced&&!terminal{continue}if terminal{if let Some(items)=v["response"]["output"].as_array_mut(){for (idx,item) in done.drain(){if idx<items.len(){items[idx]=item}else{items.push(item)}}}}
    yield Ok(event(&mut seq,v));}}};
    Response::builder()
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .body(Body::from_stream(st))
        .unwrap()
}
