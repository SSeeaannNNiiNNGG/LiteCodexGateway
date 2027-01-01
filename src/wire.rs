use super::*;
fn content(x: &V) -> String {
    if x.is_string() {
        return text(x).into();
    }
    arr(x).iter().map(|v| text(&v["text"])).collect()
}
pub fn convert(b: &V, proto: &str) -> V {
    if proto == "responses" {
        return b.clone();
    }
    let ant = proto == "anthropic";
    let mut msgs = vec![];
    let mut sys = text(&b["instructions"]).to_string();
    if b["input"].is_string() {
        msgs.push(json!({"role":"user","content":b["input"]}))
    }
    for i in arr(&b["input"]) {
        let role = text(&i["role"]);
        let c = &i["content"];
        match text(&i["type"]) {
            "function_call" => {
                let f = json!({"name":i["name"],"arguments":i["arguments"]});
                msgs.push(if ant{json!({"role":"assistant","content":[{"type":"tool_use","id":i["call_id"],"name":i["name"],"input":serde_json::from_str::<V>(text(&i["arguments"])).unwrap_or(json!({}))}]})}else{json!({"role":"assistant","tool_calls":[{"type":"function","id":i["call_id"],"function":f}]})})
            }
            "function_call_output" => {
                let v = if i["output"].is_string() {
                    i["output"].clone()
                } else {
                    json!(i["output"].to_string())
                };
                msgs.push(if ant{json!({"role":"user","content":[{"type":"tool_result","tool_use_id":i["call_id"],"content":v}]})}else{json!({"role":"tool","tool_call_id":i["call_id"],"content":v})})
            }
            _ if role == "system" || role == "developer" => {
                sys.push('\n');
                sys.push_str(&content(c))
            }
            _ if role == "assistant" || role == "user" => {
                let mut parts = vec![];
                for v in arr(c) {
                    if let Some(url) = v["image_url"].as_str() {
                        parts.push(if ant{if let Some((mime,data))=url.strip_prefix("data:").and_then(|s|s.split_once(";base64,")){json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})}else{json!({"type":"image","source":{"type":"url","url":url}})}}else{json!({"type":"image_url","image_url":{"url":url}})})
                    } else if v["text"].is_string() {
                        parts.push(json!({"type":"text","text":v["text"]}))
                    }
                }
                msgs.push(
                    json!({"role":role,"content":if c.is_string(){c.clone()}else{json!(parts)}}),
                )
            }
            _ => {}
        }
    }
    if !ant && !sys.is_empty() {
        msgs.insert(0, json!({"role":"system","content":sys}))
    }
    let mut o = json!({"model":b["model"],"messages":msgs,"stream":b["stream"]==true});
    if !ant && b["stream"] == true {
        o["stream_options"] = json!({"include_usage":true});
    }
    for k in ["temperature", "top_p"] {
        if b[k].is_number() {
            o[k] = b[k].clone()
        }
    }
    if ant {
        o["system"] = json!(sys);
        o["max_tokens"] = json!(b["max_output_tokens"].as_u64().unwrap_or(8192))
    } else if b["max_output_tokens"].is_number() {
        o["max_completion_tokens"] = b["max_output_tokens"].clone()
    }
    let tools:Vec<_>=arr(&b["tools"]).iter().filter(|t|t["type"]=="function").map(|t|if ant{json!({"name":t["name"],"description":t["description"],"input_schema":t["parameters"]})}else{json!({"type":"function","function":{"name":t["name"],"description":t["description"],"parameters":t["parameters"]}})}).collect();
    if !tools.is_empty() {
        o["tools"] = json!(tools);
        if b["tool_choice"]["type"] == "function"
            && b["tool_choice"]["name"] == "lcg_generate_image"
        {
            o["tool_choice"] = if ant {
                json!({"type":"tool","name":"lcg_generate_image"})
            } else {
                json!({"type":"function","function":{"name":"lcg_generate_image"}})
            }
        }
    }
    o
}
pub fn counts(u: &V) -> [u64; 4] {
    let get = |k: &str| u[k].as_u64().unwrap_or(0);
    let read = u["input_tokens_details"]["cached_tokens"]
        .as_u64()
        .or(u["prompt_tokens_details"]["cached_tokens"].as_u64())
        .unwrap_or(get("cache_read_input_tokens"));
    let create = get("cache_creation_input_tokens");
    let input = u["input_tokens"].as_u64().unwrap_or(get("prompt_tokens"));
    [
        if u.get("cache_read_input_tokens").is_some()
            || u.get("cache_creation_input_tokens").is_some()
        {
            input
        } else {
            input.saturating_sub(read + create)
        },
        u["output_tokens"]
            .as_u64()
            .unwrap_or(get("completion_tokens")),
        read,
        create,
    ]
}
pub fn response(v: &V, model: &str, stream: bool) -> R<String> {
    let mut items = vec![];
    let msg = &v["choices"][0]["message"];
    let mut body = content(&msg["content"]);
    let mut calls = vec![];
    for t in arr(&msg["tool_calls"]) {
        calls.push((
            t["id"].clone(),
            t["function"]["name"].clone(),
            t["function"]["arguments"].clone(),
        ))
    }
    for c in arr(&v["content"]) {
        if c["type"] == "tool_use" {
            calls.push((
                c["id"].clone(),
                c["name"].clone(),
                json!(c["input"].to_string()),
            ))
        } else {
            body.push_str(text(&c["text"]))
        }
    }
    if !body.is_empty() {
        items.push(json!({"type":"message","id":format!("msg_{}",uid()),"role":"assistant","status":"completed","content":[{"type":"output_text","text":body,"annotations":[]}]}))
    }
    for (id, name, args) in calls {
        items.push(json!({"type":"function_call","id":format!("fc_{}",uid()),"call_id":id,"name":name,"arguments":args,"status":"completed"}))
    }
    if items.is_empty() {
        return Err("Empty upstream response".into());
    }
    let [i, o, r, w] = counts(&v["usage"]);
    let mut resp = json!({"object":"response","id":format!("resp_{}",uid()),"created_at":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),"model":model,"status":"in_progress","output":[],"error":null});
    let mut s = String::new();
    let mut seq = 0;
    let mut emit = |kind: &str, mut x: V| {
        x["type"] = json!(kind);
        x["sequence_number"] = json!(seq);
        seq += 1;
        s.push_str(&format!("event: {kind}\ndata: {x}\n\n"))
    };
    emit("response.created", json!({"response":resp}));
    for (j, it) in items.iter().enumerate() {
        let mut start = it.clone();
        start["status"] = json!("in_progress");
        let call = it["type"] == "function_call";
        if call {
            start["arguments"] = json!("")
        } else {
            start["content"] = json!([])
        }
        emit(
            "response.output_item.added",
            json!({"output_index":j,"item":start}),
        );
        if call {
            emit(
                "response.function_call_arguments.delta",
                json!({"output_index":j,"item_id":it["id"],"delta":it["arguments"]}),
            );
            emit(
                "response.function_call_arguments.done",
                json!({"output_index":j,"item_id":it["id"],"arguments":it["arguments"]}),
            )
        } else {
            emit(
                "response.content_part.added",
                json!({"output_index":j,"item_id":it["id"],"content_index":0,"part":{"type":"output_text","text":"","annotations":[]}}),
            );
            emit(
                "response.output_text.delta",
                json!({"output_index":j,"item_id":it["id"],"content_index":0,"delta":body}),
            );
            emit(
                "response.output_text.done",
                json!({"output_index":j,"item_id":it["id"],"content_index":0,"text":body}),
            );
            emit(
                "response.content_part.done",
                json!({"output_index":j,"item_id":it["id"],"content_index":0,"part":it["content"][0]}),
            )
        }
        emit(
            "response.output_item.done",
            json!({"output_index":j,"item":it}),
        )
    }
    resp["output"] = json!(items);
    resp["status"] = json!("completed");
    resp["usage"] = json!({"input_tokens":i+r+w,"output_tokens":o,"input_tokens_details":{"cached_tokens":r},"total_tokens":i+r+w+o});
    emit("response.completed", json!({"response":resp}));
    Ok(if stream { s } else { resp.to_string() })
}
