use super::*;
use std::collections::BTreeMap;
pub struct Bridge {
    pub(crate) resp: V,
    seq: u64,
    items: Vec<V>,
    index: BTreeMap<String, usize>,
    pub usage: V,
    pub done: bool,
    pub failed: bool,
    limited: bool,
}
impl Bridge {
    pub fn new(model: &str) -> Self {
        Self {
            resp: json!({"id":format!("resp_{}",uid()),"object":"response","created_at":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),"status":"in_progress","model":model,"output":[],"error":null}),
            seq: 0,
            items: vec![],
            index: BTreeMap::new(),
            usage: V::Null,
            done: false,
            failed: false,
            limited: false,
        }
    }
    fn event(&mut self, k: &str, mut data: V) -> String {
        data["type"] = json!(k);
        data["sequence_number"] = json!(self.seq);
        self.seq += 1;
        format!("event: {k}\ndata: {data}\n\n")
    }
    fn append(&mut self, key: String, call: &V, delta: &str) -> String {
        let mut result = String::new();
        let tool = key.starts_with('f');
        let j = if let Some(n) = self.index.get(&key) {
            *n
        } else {
            let j = self.items.len();
            let id = uid();
            let item = if tool {
                json!({"type":"function_call","id":format!("fc_{id}"),"call_id":call["id"],"name":call["name"].as_str().or(call["function"]["name"].as_str()).unwrap_or_default(),"arguments":"","status":"in_progress"})
            } else {
                json!({"type":"message","id":format!("msg_{id}"),"role":"assistant","content":[],"status":"in_progress"})
            };
            result += &self.event(
                "response.output_item.added",
                json!({"output_index":j,"item":item}),
            );
            self.index.insert(key, j);
            self.items.push(item);
            if !tool {
                let part = json!({"type":"output_text","text":"","annotations":[]});
                self.items[j]["content"] = json!([part]);
                result+=&self.event("response.content_part.added",json!({"output_index":j,"item_id":self.items[j]["id"],"content_index":0,"part":part}))
            }
            j
        };
        if !delta.is_empty() {
            let x = if tool {
                &mut self.items[j]["arguments"]
            } else {
                &mut self.items[j]["content"][0]["text"]
            };
            if let V::String(s) = x {
                s.push_str(delta)
            }
            let mut ev = json!({"output_index":j,"item_id":self.items[j]["id"],"delta":delta});
            if !tool {
                ev["content_index"] = json!(0)
            }
            result += &self.event(
                if tool {
                    "response.function_call_arguments.delta"
                } else {
                    "response.output_text.delta"
                },
                ev,
            )
        }
        result
    }
    pub fn line(&mut self, line: &[u8]) -> String {
        if self.done {
            return String::new();
        }
        let Ok(v) = serde_json::from_slice::<V>(line) else {
            if line.trim_ascii() == b"[DONE]" {
                return self.finish(true);
            }
            return String::new();
        };
        if v["type"] == "error" || v["error"].is_object() {
            return self.finish(false);
        }
        let mut s = String::new();
        if self.seq == 0 {
            s += &self.event("response.created", json!({"response":self.resp}))
        }
        for u in [&v["message"]["usage"], &v["usage"]] {
            if let Some(o) = u.as_object() {
                for (k, x) in o {
                    self.usage[k] = x.clone()
                }
            }
        }
        let choice = &v["choices"][0];
        let delta = &choice["delta"];
        if choice["finish_reason"] == "length" || v["delta"]["stop_reason"] == "max_tokens" {
            self.limited = true
        }
        if let Some(t) = delta["content"].as_str().filter(|x| !x.is_empty()) {
            s += &self.append("text".into(), &V::Null, t)
        }
        for c in arr(&delta["tool_calls"]) {
            s += &self.append(
                format!("f{}", c["index"]),
                c,
                text(&c["function"]["arguments"]),
            )
        }
        let idx = &v["index"];
        let block = &v["content_block"];
        match text(&v["type"]) {
            "content_block_start" if block["type"] == "tool_use" => {
                s += &self.append(format!("f{idx}"), block, "")
            }
            "content_block_start" if block["type"] == "text" => {
                s += &self.append(format!("t{idx}"), block, text(&block["text"]))
            }
            "content_block_delta" => {
                let d = &v["delta"];
                if let Some(t) = d["text"].as_str() {
                    s += &self.append(format!("t{idx}"), block, t)
                }
                if let Some(t) = d["partial_json"].as_str() {
                    s += &self.append(format!("f{idx}"), block, t)
                }
            }
            "message_stop" => s += &self.finish(true),
            _ => {}
        }
        s
    }
    pub fn finish(&mut self, ok: bool) -> String {
        if self.done {
            return String::new();
        }
        self.done = true;
        if !ok || self.items.is_empty() {
            self.failed = true;
            self.resp["status"] = json!("failed");
            self.resp["error"] =
                json!({"code":"server_error","message":"Upstream stream interrupted or empty"});
            return self.event("response.failed", json!({"response":self.resp}));
        }
        let mut s = String::new();
        for j in 0..self.items.len() {
            self.items[j]["status"] = json!("completed");
            let it = self.items[j].clone();
            if it["type"] == "function_call" {
                s += &self.event(
                    "response.function_call_arguments.done",
                    json!({"output_index":j,"item_id":it["id"],"arguments":it["arguments"]}),
                )
            } else {
                let part = &it["content"][0];
                s+=&self.event("response.output_text.done",json!({"output_index":j,"content_index":0,"item_id":it["id"],"text":part["text"]}));
                s += &self.event(
                    "response.content_part.done",
                    json!({"output_index":j,"content_index":0,"item_id":it["id"],"part":part}),
                )
            }
            s += &self.event(
                "response.output_item.done",
                json!({"output_index":j,"item":it}),
            )
        }
        let [i, o, r, w] = wire::counts(&self.usage);
        self.resp["usage"] = json!({"input_tokens":i+r+w,"output_tokens":o,"total_tokens":i+r+w+o,"input_tokens_details":{"cached_tokens":r}});
        self.resp["output"] = json!(self.items);
        self.resp["status"] = json!(if self.limited {
            "incomplete"
        } else {
            "completed"
        });
        if self.limited {
            self.resp["incomplete_details"] = json!({"reason":"max_output_tokens"})
        }
        s += &self.event(
            if self.limited {
                "response.incomplete"
            } else {
                "response.completed"
            },
            json!({"response":self.resp}),
        );
        s
    }
}
