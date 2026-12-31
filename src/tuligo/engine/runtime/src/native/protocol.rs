//! MCP stdio. Accept inline data only. No file paths, child processes, or DLL loading
//! from tool arguments. Explicit output and device choices belong to the local CLI.
use super::*;
use std::io::BufRead;

fn tools() -> Value {
    let schema = |keys: &[&str], required: &str| {
        let mut props = json!({});
        for k in keys {
            props[*k] = json!({"type":"object"});
        }
        json!({"type":"object","properties":props,"required":[required],"additionalProperties":false})
    };
    json!([
        {"name":"tuligo_model","description":"Build a static GLB in memory and measure it. Supply a Tuligo model object (metres_per_unit=1, parts and optional materials) and optional inspection rules. Does not save files.",
            "inputSchema":schema(&["model","rules"],"model")},
        {"name":"tuligo_direct","description":"Check shot timing, reading time and preview frame selection before rendering. Supply a beat sheet and optional previous sheet or video.",
            "inputSchema":schema(&["beats","previous","video"],"beats")},
        {"name":"tuligo_timeline","description":"Sample a video object with fps and keyframes. Returns the first and last pose and frame count.",
            "inputSchema":schema(&["video"],"video")},
        {"name":"tuligo_gait","description":"Check biped contacts and leg reach. Supply a plan with fps, frames and a gait object. No files are opened.",
            "inputSchema":schema(&["plan"],"plan")},
        {"name":"tuligo_rig","description":"Bind an inline model and check an animated pose and shoe contacts in memory. Supply a project with model, rig and video.",
            "inputSchema":schema(&["project"],"project")},
        {"name":"tuligo_film_plan","description":"Validate a multi-shot edit with camera poses, transition overlaps and audio cues. Returns frame boundaries without opening external media.",
            "inputSchema":schema(&["plan"],"plan")}
    ])
}
fn call(name: &str, args: &Value) -> Result<Value> {
    match name {
        "tuligo_gait" => {
            let p = &args["plan"];
            let fps = p["fps"].as_u64().ok_or("Expected integer fps")? as usize;
            let frames = p["frames"]
                .as_u64()
                .filter(|v| *v <= 3600)
                .ok_or("Use 1..3600 inline frames")? as usize;
            Ok(gait::solve(&p["gait"], fps, frames)?.report)
        }
        "tuligo_rig" => {
            let p = &args["project"];
            if p.get("glb").is_some() || p.get("rig").is_none() {
                return Err("Specify an inline model and rig".into());
            }
            let mesh = geometry::model(&p["model"])?;
            let (_, take) = rig::prepare(p, mesh, 0)?;
            Ok(take.ok_or("Missing rig")?.report)
        }
        "tuligo_film_plan" => production::describe(args["plan"].clone(), &Options::default()),
        "tuligo_model" => geometry::inspect(&geometry::model(&args["model"])?, args.get("rules")),
        "tuligo_direct" => direction::plan_beats(
            &args["beats"],
            args.get("previous"),
            Some(args).filter(|a| a.get("video").is_some()),
        ),
        "tuligo_timeline" => {
            let poses = direction::timeline(&args["video"])?;
            Ok(json!({"frames":poses.len(),"first":poses.first(),"last":poses.last()}))
        }
        _ => Err("Unknown tool".into()),
    }
}
fn failure(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn reply(request: &Value, ready: &mut bool) -> Option<Value> {
    let id = &request["id"];
    if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
        return Some(failure(id, -32600, "Invalid request"));
    }
    let method = request["method"].as_str().unwrap();
    request.get("id")?;
    let params = &request["params"];
    let result = match method {
        "initialize" => {
            *ready = true;
            json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"tuligo-native","version":VERSION}})
        }
        "ping" => json!({}),
        _ if !*ready => return Some(failure(id, -32002, "Initialize the server first")),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = &params["arguments"];
            let Some(tool) = tools()
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["name"] == name)
                .cloned()
            else {
                return Some(failure(id, -32602, "Unknown tool"));
            };
            let schema = &tool["inputSchema"];
            if !args.as_object().is_some_and(|o| {
                o.iter()
                    .all(|(k, v)| schema["properties"].get(k).is_some() && v.is_object())
                    && o.contains_key(schema["required"][0].as_str().unwrap())
            }) {
                return Some(failure(
                    id,
                    -32602,
                    "Supply only the documented inline objects",
                ));
            }
            match call(name, args) {
                Ok(v) => {
                    json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v,"isError":false})
                }
                Err(e) => json!({"content":[{"type":"text","text":e}],"isError":true}),
            }
        }
        _ => return Some(failure(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub(super) fn serve() -> i32 {
    let mut ready = false;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { return 1 };
        let response = match parse(line.as_bytes()) {
            Ok(request) => reply(&request, &mut ready),
            Err(_) => Some(failure(&Value::Null, -32700, "Parse error")),
        };
        if let Some(msg) = response {
            if writeln!(out, "{msg}").and_then(|_| out.flush()).is_err() {
                return 1;
            }
        }
    }
    0
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initialize_list_and_call_without_file_access() {
        let mut ready = false;
        let req = |id: i32, method: &str, params: Value| json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        assert_eq!(
            reply(&req(0, "tools/list", json!({})), &mut ready).unwrap()["error"]["code"],
            -32002
        );
        let init = reply(
            &req(1, "initialize", json!({"protocolVersion":"2025-06-18"})),
            &mut ready,
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "tuligo-native");
        assert!(reply(
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            &mut ready
        )
        .is_none());
        assert_eq!(
            reply(&req(2, "tools/list", json!({})), &mut ready).unwrap()["result"]["tools"]
                .as_array()
                .unwrap()
                .len(),
            6
        );
        let params = json!({"name":"tuligo_timeline","arguments":{"video":{"fps":24,"keyframes":[{"frame":0},{"frame":3}]}}});
        let got = reply(&req(3, "tools/call", params), &mut ready).unwrap();
        assert_eq!(got["result"]["structuredContent"]["frames"], 4);
        let path = json!({"name":"tuligo_model","arguments":{"model":"secret.glb"}});
        assert_eq!(
            reply(&req(4, "tools/call", path), &mut ready).unwrap()["error"]["code"],
            -32602
        );
    }
}
