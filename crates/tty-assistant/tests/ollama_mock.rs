//! Chat ↔ Ollama ↔ MCP sin Ollama real: un servidor HTTP local imita `/api/*` y un servidor
//! MCP falso (python3) responde por stdio. Las variables de entorno son globales del proceso,
//! así que cada prueba toma `LOCK`.

#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tty_assistant::{Chat, Settings, Step, TokenUsage, write_usage};

static LOCK: Mutex<()> = Mutex::new(());

/// (estado HTTP, cuerpo, retardo en ms)
type Reply = (u16, String, u64);
type Handler = dyn Fn(&str, &Value) -> Reply + Send + Sync;

struct Mock {
    port: u16,
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}

fn serve(handler: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (handler, log): (Arc<Handler>, _) = (Arc::new(handler), requests.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (handler, log) = (handler.clone(), log.clone());
            std::thread::spawn(move || answer(stream, &*handler, &log));
        }
    });
    Mock { port, requests }
}

fn answer(mut stream: TcpStream, handler: &Handler, log: &Mutex<Vec<(String, Value)>>) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let (head_end, length) = loop {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            break (pos + 4, length);
        }
    };
    while raw.len() < head_end + length {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let path = String::from_utf8_lossy(&raw).split_whitespace().nth(1).unwrap_or("").to_owned();
    let body: Value = serde_json::from_slice(&raw[head_end..]).unwrap_or(Value::Null);
    log.lock().unwrap().push((path.clone(), body.clone()));
    let (status, text, delay) = handler(&path, &body);
    std::thread::sleep(Duration::from_millis(delay));
    let reply = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
    let _ = stream.write_all(reply.as_bytes());
}

fn ok(value: Value) -> Reply {
    (200, value.to_string(), 0)
}

/// Líneas NDJSON como las emite `/api/chat` con `stream: true`.
fn ndjson(parts: &[Value]) -> Reply {
    (200, parts.iter().map(|p| format!("{p}\n")).collect(), 0)
}

fn local_show() -> Value {
    json!({"model_info": {"general.architecture": "llama", "llama.context_length": 4096}})
}

/// Fija el destino de Ollama; deja el entorno tomado mientras viva el guardián.
fn target(port: u16) {
    // SAFETY: las pruebas de este archivo se serializan con `LOCK`.
    unsafe { std::env::set_var("INEXOTTY_OLLAMA", format!("http://127.0.0.1:{port}")) };
}

fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

const FAKE_MCP: &str = r#"
import sys, json
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    if m["method"] == "initialize":
        r = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "falso", "version": "1"}}
    elif m["method"] == "tools/list":
        r = {"tools": [{"name": "eco", "description": "Devuelve el texto", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}]}
    else:
        r = {"content": [{"type": "text", "text": "eco: " + m["params"]["arguments"].get("text", "")}]}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}) + "\n")
    sys.stdout.flush()
"#;

/// Escribe un `mcp.json` con el servidor falso y lo señala con `INEXOTTY_MCP`.
fn mcp_config(dir: &Path, extra: Value) -> Chat {
    let mut servers = json!({"falso": {"command": "python3", "args": ["-c", FAKE_MCP]}});
    servers.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let path = dir.join("mcp.json");
    std::fs::write(&path, json!({"mcpServers": servers}).to_string()).unwrap();
    // SAFETY: serializado con `LOCK`.
    unsafe { std::env::set_var("INEXOTTY_MCP", &path) };
    Chat::new("modelo")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("inexotty-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn servidor_caido_da_error_de_conexion() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    target(closed_port());
    let error = Chat::models().unwrap_err();
    assert!(error.starts_with("Error de conexión"), "{error}");
    assert!(Chat::running_models().is_err());
    assert!(Chat::unload_all().is_err());
    // Un servidor caído no se confunde con un modelo ausente.
    let mut chat = Chat::new("modelo");
    let error = chat.send("hola").unwrap_err();
    assert!(error.starts_with("Ollama no responde: Error de conexión"), "{error}");
    assert_eq!(chat.usage.prompt + chat.usage.generated, 0);
}

#[test]
fn modelo_ausente_o_remoto_se_rechaza() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mock = serve(|path, body| match path {
        "/api/tags" => ok(json!({"models": [{"name": "local"}, {"name": "gpt-cloud"}, {"name": "remoto"}, {"name": "roto"}]})),
        "/api/show" => match body["model"].as_str().unwrap_or("") {
            "local:local" => ok(local_show()),
            "remoto:local" => ok(json!({"remote_host": "https://x", "model_info": {"general.architecture": "llama"}})),
            _ => (404, r#"{"error":"model not found"}"#.into(), 0),
        },
        _ => (404, String::new(), 0),
    });
    target(mock.port);
    assert_eq!(Chat::models().unwrap(), ["local"], "fuera nube, remotos y los que /api/show no conoce");
    let mut chat = Chat::new("fantasma");
    assert_eq!(chat.send("hola").unwrap_err(), "El modelo no está disponible en local");
    assert!(mock.requests.lock().unwrap().iter().all(|(p, _)| p != "/api/chat"), "no se pide chat a un modelo no local");
}

#[test]
fn lista_de_modelos_sin_respuesta_agota_el_tiempo() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mock = serve(|_, _| (200, r#"{"models":[]}"#.into(), 4_000));
    target(mock.port);
    let start = Instant::now();
    assert!(Chat::models().is_err(), "debe fallar por tiempo, no colgarse");
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}

#[test]
fn respuestas_invalidas_de_ollama() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mock = serve(|path, _| match path {
        "/api/tags" => ok(json!({"sin": "models"})),
        "/api/ps" => ok(json!({"models": [{"name": 7}]})),
        _ => (200, "no es json".into(), 0),
    });
    target(mock.port);
    assert_eq!(Chat::models().unwrap_err(), "Ollama no devolvió la lista de modelos");
    assert!(Chat::running_models().unwrap_err().starts_with("Lista de modelos cargados inválida"));
}

#[test]
fn modelos_cargados_y_descarga() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mock = serve(|path, _| match path {
        "/api/ps" => ok(json!({"models": [{"name": "a:local", "size": 100, "size_vram": 60}, {"name": "b:local", "size": 5}]})),
        _ => ok(json!({})),
    });
    target(mock.port);
    let running = Chat::running_models().unwrap();
    assert_eq!((running.len(), running[0].size_vram, running[1].size_vram), (2, 60, 0), "size_vram es opcional");
    assert_eq!(Chat::unload_all().unwrap(), 2);
    let log = mock.requests.lock().unwrap();
    let unloads: Vec<_> = log.iter().filter(|(p, _)| p == "/api/generate").collect();
    assert_eq!(unloads.len(), 2);
    assert!(unloads.iter().all(|(_, b)| b["keep_alive"] == 0));
}

#[test]
fn error_en_mitad_del_stream_no_suma_consumo() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mock = serve(|path, _| match path {
        "/api/show" => ok(local_show()),
        _ => ndjson(&[json!({"message": {"content": "par"}}), json!({"error": "model requires more system memory"})]),
    });
    target(mock.port);
    let mut chat = Chat::new("modelo");
    assert_eq!(chat.send("hola").unwrap_err(), "Ollama: model requires more system memory");
    assert_eq!(chat.usage.prompt + chat.usage.generated, 0);
}

#[test]
fn herramienta_mcp_con_permiso_y_consumo_acumulado() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("mcp-ok");
    let mock = serve(|path, body| {
        if path == "/api/show" {
            return ok(local_show());
        }
        let rounds = body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").count();
        if rounds == 0 {
            ndjson(&[
                json!({"message": {"content": "", "tool_calls": [{"function": {"name": "mcp_falso_eco", "arguments": {"text": "hola"}}}]}}),
                json!({"done": true, "prompt_eval_count": 100, "eval_count": 10}),
            ])
        } else {
            ndjson(&[json!({"message": {"content": "listo"}}), json!({"done": true, "prompt_eval_count": 150, "eval_count": 5})])
        }
    });
    target(mock.port);
    let mut chat = mcp_config(&dir, json!({"roto": {"command": "no-existe-este-programa"}}));
    let notes = chat.apply(Settings { model: "modelo".into(), web: false, equipment: false, ..Settings::default() });
    assert!(notes.iter().any(|n| n.starts_with("Plugins: no arrancó roto")), "{notes:?}");
    assert_eq!(chat.plugin_tools(), ["mcp_falso_eco"]);

    let (mut asked, mut steps) = (Vec::new(), Vec::new());
    let answer = chat
        .send_with_steps("usa eco", Path::new("."), |name, args| { asked.push((name.to_owned(), args.clone())); true }, |s| steps.push(s))
        .unwrap();
    assert_eq!(answer, "listo");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1["server"], "falso", "el permiso muestra de qué servidor viene");
    assert_eq!(asked[0].1["arguments"]["text"], "hola");
    assert!(steps.iter().any(|s| matches!(s, Step::Finished { ok: true, output, .. } if output == "eco: hola")), "{steps:?}");
    assert_eq!((chat.usage.prompt, chat.usage.generated), (250, 15), "suma de las dos vueltas");
    assert!(chat.context_note().contains("contexto"), "{}", chat.context_note());

    // Solo las herramientas de plugins llegan al modelo cuando web y equipo están apagados.
    let log = mock.requests.lock().unwrap();
    let chats: Vec<_> = log.iter().filter(|(p, _)| p == "/api/chat").collect();
    let names: Vec<_> = chats[0].1["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["mcp_falso_eco"]);
    let tool_msg = chats[1].1["messages"].as_array().unwrap().iter().find(|m| m["role"] == "tool").unwrap();
    assert_eq!(tool_msg["content"], "eco: hola");

    // El consumo se publica para la barra lateral sin dejar temporales.
    let counters = dir.join("1-1.json");
    write_usage(&counters, chat.usage).unwrap();
    let back: TokenUsage = serde_json::from_slice(&std::fs::read(&counters).unwrap()).unwrap();
    assert_eq!((back.prompt, back.generated), (250, 15));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn herramienta_mcp_denegada_o_con_plugins_apagados_no_se_ejecuta() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("mcp-deny");
    let mock = serve(|path, body| {
        if path == "/api/show" {
            return ok(local_show());
        }
        if body["messages"].as_array().unwrap().iter().any(|m| m["role"] == "tool") {
            return ndjson(&[json!({"message": {"content": "vale"}}), json!({"prompt_eval_count": 1, "eval_count": 1})]);
        }
        ndjson(&[json!({"message": {"content": "", "tool_calls": [{"function": {"name": "mcp_falso_eco", "arguments": {"text": "x"}}}]}}), json!({"prompt_eval_count": 1, "eval_count": 1})])
    });
    target(mock.port);
    let mut chat = mcp_config(&dir, json!({}));
    chat.apply(Settings { model: "modelo".into(), ..Settings::default() });

    let mut steps = Vec::new();
    chat.send_with_steps("usa eco", Path::new("."), |_, _| false, |s| steps.push(s)).unwrap();
    assert!(steps.iter().any(|s| matches!(s, Step::Denied)));
    assert!(!steps.iter().any(|s| matches!(s, Step::Finished { .. })), "una acción denegada no se ejecuta ni se muestra como terminada");

    // Con plugins apagados el servidor se suelta y una llamada a su herramienta es «desconocida».
    chat.apply(Settings { model: "modelo".into(), plugins: false, ..Settings::default() });
    assert!(chat.plugin_tools().is_empty());
    chat.reset(); // si no, el historial ya trae un resultado de herramienta y el mock no la vuelve a pedir
    let mut asked = 0;
    let mut steps = Vec::new();
    chat.send_with_steps("otra vez", Path::new("."), |_, _| { asked += 1; true }, |s| steps.push(s)).unwrap();
    assert_eq!(asked, 0, "no se pide permiso para algo que no existe");
    assert!(steps.iter().any(|s| matches!(s, Step::Finished { ok: false, output, .. } if output.contains("Herramienta desconocida"))), "{steps:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
