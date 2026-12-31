//! MCP stdio. Accept inline data only. No file paths, child processes, or DLL loading
//! from tool arguments. Explicit output and device choices belong to the local CLI.
use super::*;
use mesh::author::Editor;
use std::io::BufRead;

fn tools() -> Value {
    let schema = |keys: &[&str], required: &str| {
        let mut props = json!({});
        for k in keys {
            props[*k] = json!({"type":if *k == "brief" { "boolean" } else { "object" }});
        }
        json!({"type":"object","properties":props,"required":[required],"additionalProperties":false})
    };
    json!([
        {"name":"tuligo_guide","description":"List tasks with {} or request one minimal input and CLI argv with {topic:'city'}. Discovery only. Does not run a command or open files.",
            "inputSchema":{"type":"object","properties":{"topic":{"type":"string"}},"additionalProperties":false}},
        {"name":"tuligo_edit","description":"Resident mesh editor. Open with command {cmd:open} and an inline model once (session CLI can preload a GLB). Then use list, query, apply (nodes), set (id,params), remove, plan, replay, undo, redo, state. Select by faces, plane, vertices, edges, ray, normal or box. Nodes need id, primitive, op. No file access.",
            "inputSchema":schema(&["command","model"],"command")},
        {"name":"tuligo_model","description":"Measure an inline model (metres_per_unit=1, parts, optional materials) with optional rules. Use brief=true for counts and issues. Failed checks return isError with findings. No files.",
            "inputSchema":schema(&["model","rules","brief"],"model")},
        {"name":"tuligo_direct","description":"Check shot timing, reading time and preview frame selection before rendering. Supply a beat sheet and optional previous sheet or video.",
            "inputSchema":schema(&["beats","previous","video"],"beats")},
        {"name":"tuligo_timeline","description":"Sample a video object with fps and keyframes. Returns the first and last pose and frame count.",
            "inputSchema":schema(&["video"],"video")},
        {"name":"tuligo_gait","description":"Check biped contacts and leg reach. Supply a plan with fps, frames and a gait object. No files are opened.",
            "inputSchema":schema(&["plan"],"plan")},
        {"name":"tuligo_rig","description":"Check an inline project's model, rig, video and optional pose rules in memory. Use brief=true for a summary. Failed checks return isError with findings.",
            "inputSchema":schema(&["project","brief"],"project")},
        {"name":"tuligo_film_plan","description":"Validate a multi-shot edit with camera poses, transition overlaps and audio cues. Returns frame boundaries without opening external media.",
            "inputSchema":schema(&["plan"],"plan")}
    ])
}
fn call(name: &str, args: &Value, doc: &mut Option<Editor>) -> Result<Value> {
    match name {
        "tuligo_guide" => agent::guide(args["topic"].as_str()),
        "tuligo_edit" => {
            let cmd = &args["command"];
            if cmd["cmd"] == "open" {
                if doc.is_some() {
                    return Err("A document is already open in this session".into());
                }
                if cmd.as_object().is_none_or(|x| x.len() != 1) {
                    return Err("Supply only cmd=open with an inline model".into());
                }
                *doc = Some(Editor::open(geometry::model(&args["model"])?)?);
                return doc.as_mut().unwrap().command(&json!({"cmd":"list"}), false);
            }
            if args.get("model").is_some() {
                return Err("Only open accepts a model".into());
            }
            doc.as_mut()
                .ok_or("Open an inline model first")?
                .command(cmd, false)
        }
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
            let (pose, take) = rig::prepare(p, mesh, 0)?;
            let mut report = take.ok_or("Missing rig")?.report;
            rig::inspect_pose(&pose, p, &mut report)?;
            Ok(report)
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
pub(super) fn reply(request: &Value, ready: &mut bool, doc: &mut Option<Editor>) -> Option<Value> {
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
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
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
                    .all(|(k, v)| match schema["properties"][k]["type"].as_str() {
                        Some("object") => v.is_object(),
                        Some("boolean") => v.is_boolean(),
                        Some("string") => v.is_string(),
                        _ => false,
                    })
                    && schema["required"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .all(|key| key.as_str().is_some_and(|k| o.contains_key(k)))
            }) {
                return Some(failure(
                    id,
                    -32602,
                    "Supply only the documented inline arguments",
                ));
            }
            match call(name, args, doc) {
                Ok(v) => {
                    let review = needs_review(&v);
                    let result = match name {
                        "tuligo_model" if args["brief"] == true => {
                            agent::summary("inspect", &[], &v)
                        }
                        "tuligo_rig" if args["brief"] == true => agent::summary("rig", &[], &v),
                        _ => v,
                    };
                    json!({"content":[{"type":"text","text":result.to_string()}],"structuredContent":result,"isError":review})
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
    let mut doc = None;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { return 1 };
        let response = match parse(line.as_bytes()) {
            Ok(request) => reply(&request, &mut ready, &mut doc),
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
        let mut doc = None;
        let mut reply = |r: &Value, b: &mut bool| super::reply(r, b, &mut doc);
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
        let listed = reply(&req(2, "tools/list", json!({})), &mut ready).unwrap();
        let names: std::collections::BTreeSet<_> = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect();
        let mut documented = std::collections::BTreeSet::from(["tuligo_guide".to_owned()]);
        for name in agent::guide(None).unwrap()["tasks"]
            .as_object()
            .unwrap()
            .keys()
        {
            if let Some(mcp) = agent::guide(Some(name)).unwrap()["mcp"].as_str() {
                documented.insert(mcp.to_owned());
            }
        }
        assert_eq!(names, documented);
        let guide = json!({"name":"tuligo_guide","arguments":{"topic":"city"}});
        assert_eq!(
            reply(&req(5, "tools/call", guide), &mut ready).unwrap()["result"]["structuredContent"],
            agent::guide(Some("city")).unwrap()
        );
        let bad = json!({"name":"tuligo_guide","arguments":{"topic":"model","path":"a.json"}});
        assert_eq!(
            reply(&req(6, "tools/call", bad), &mut ready).unwrap()["error"]["code"],
            -32602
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

    #[test]
    fn inline_reviews_match_cli_and_keep_measured_evidence() {
        let mut model = agent::guide(Some("model")).unwrap()["input"].clone();
        let rules = agent::guide(Some("assembly")).unwrap()["input"].clone();
        let check = |model: &Value, brief: Value| {
            let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":"tuligo_model","arguments":{"model":model,"rules":rules,"brief":brief}}});
            reply(&request, &mut true, &mut None).unwrap()
        };
        assert_eq!(check(&model, json!(true))["result"]["isError"], false);
        assert_eq!(check(&model, json!("true"))["error"]["code"], -32602);
        model["parts"][0]["origin"] = json!([0, 0, 1]);
        let full = check(&model, json!(false));
        let compact = check(&model, json!(true));
        assert_eq!(full["result"]["isError"], true);
        assert_eq!(compact["result"]["isError"], true);
        let data = &compact["result"]["structuredContent"];
        assert_eq!(data["assembly"]["ungrounded_examples"][0][0], "Base");
        assert_eq!(
            data,
            &agent::summary("inspect", &[], &full["result"]["structuredContent"])
        );
        assert_eq!(compact["result"]["content"][0]["text"], data.to_string());
    }
}
