//! Cliente mínimo de MCP (Model Context Protocol) por stdio, para que un modelo local
//! use las herramientas de los servidores que el usuario ha configurado.
//!
//! Los servidores se leen de `~/.config/inexotty/mcp.json`, con la misma forma que usan
//! otros clientes: `{"mcpServers": {"nombre": {"command": "npx", "args": ["…"], "env": {}}}}`.
//! El archivo es del usuario y nada de lo que diga un modelo o una página lo cambia. Cada
//! llamada a una herramienta pide permiso en la terminal antes de ejecutarse.

use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

/// Versión del protocolo que se propone; el servidor puede responder con otra anterior.
const PROTOCOL: &str = "2025-11-25";
const STARTUP: Duration = Duration::from_secs(20);
const CALL: Duration = Duration::from_secs(60);
const MAX_SERVERS: usize = 8;
const MAX_TOOLS: usize = 64;
const MAX_PAGES: usize = 5;
const MAX_LINE: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// Ruta del archivo de servidores; `INEXOTTY_MCP` la sustituye (pruebas y casos especiales).
pub fn config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("INEXOTTY_MCP") {
        return Some(path.into());
    }
    Some(crate::home_dir()?.join(".config/inexotty/mcp.json"))
}

/// Lee los servidores del archivo; sin archivo no hay servidores y no es un error.
pub fn load_config() -> Result<Vec<ServerConfig>, String> {
    let Some(path) = config_path() else { return Ok(Vec::new()) };
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
        Ok(meta) if !meta.is_file() || meta.len() > 256 * 1024 => return Err("mcp.json no es válido".into()),
        Ok(_) => {}
    }
    parse_config(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?)
}

pub fn parse_config(text: &str) -> Result<Vec<ServerConfig>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("mcp.json inválido: {e}"))?;
    let Some(map) = value.get("mcpServers").or_else(|| value.get("servers")).and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (name, entry) in map {
        if entry["disabled"].as_bool() == Some(true) {
            continue;
        }
        let Some(command) = entry["command"].as_str().filter(|c| !c.is_empty()) else { continue };
        let args = entry["args"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let env = entry["env"]
            .as_object()
            .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect())
            .unwrap_or_default();
        out.push(ServerConfig { name: name.clone(), command: command.to_owned(), args, env });
    }
    Ok(out)
}

/// Carpetas donde buscar programas: la app abierta desde el Finder no recibe el `PATH` de la shell.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = crate::home_dir() {
        for extra in [".local/bin", ".bun/bin", ".npm-global/bin", ".cargo/bin"] {
            dirs.push(home.join(extra));
        }
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    dirs
}

fn resolve(command: &str) -> Option<PathBuf> {
    if command.contains(['/', std::path::MAIN_SEPARATOR]) {
        let path = PathBuf::from(command);
        return path.is_file().then_some(path);
    }
    let names: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    search_dirs().into_iter().flat_map(|d| names.iter().map(move |ext| d.join(format!("{command}{ext}")))).find(|p| p.is_file())
}

fn sanitize(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

#[derive(Clone, Debug)]
pub struct Tool {
    server: usize,
    /// Nombre que ve el modelo: `mcp_<servidor>_<herramienta>`.
    pub qualified: String,
    name: String,
    pub description: String,
    pub schema: Value,
}

struct Running {
    name: String,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        #[cfg(unix)]
        // El servidor lidera su propio grupo: así caen también sus procesos hijos (npx → node).
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGTERM);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Running {
    fn spawn(config: &ServerConfig) -> Result<Self, String> {
        let program = resolve(&config.command).ok_or_else(|| format!("no se encuentra «{}»", config.command))?;
        let path = std::env::join_paths(search_dirs()).map_err(|e| e.to_string())?;
        let mut command = Command::new(program);
        command
            .args(&config.args)
            .envs(&config.env)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let stdin = child.stdin.take().ok_or("sin entrada")?;
        let stdout = child.stdout.take().ok_or("sin salida")?;
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.len() <= MAX_LINE && sender.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self { name: config.name.clone(), child, stdin, lines, next: 1 })
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        let mut line = message.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).and_then(|()| self.stdin.flush()).map_err(|e| e.to_string())
    }

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.checked_duration_since(Instant::now()).ok_or("tiempo agotado")?;
            let line = self.lines.recv_timeout(left).map_err(|e| match e {
                RecvTimeoutError::Timeout => "tiempo agotado".to_owned(),
                RecvTimeoutError::Disconnected => "el servidor se ha cerrado".to_owned(),
            })?;
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            if message.get("method").is_some() {
                // Petición o aviso del servidor: solo se contesta a `ping`; lo demás no se admite.
                if let Some(request_id) = message.get("id") {
                    let reply = if message["method"] == "ping" {
                        json!({"jsonrpc": "2.0", "id": request_id, "result": {}})
                    } else {
                        json!({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32601, "message": "No admitido"}})
                    };
                    let _ = self.send(&reply);
                }
                continue;
            }
            if message.get("id") != Some(&json!(id)) {
                continue;
            }
            if let Some(error) = message.get("error") {
                return Err(error["message"].as_str().unwrap_or("error del servidor").to_owned());
            }
            return Ok(message["result"].clone());
        }
    }

    fn initialize(&mut self) -> Result<(), String> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "iNexoTTY", "version": env!("CARGO_PKG_VERSION")}
            }),
            STARTUP,
        )?;
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
    }

    fn list_tools(&mut self) -> Result<Vec<Value>, String> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let params = cursor.as_ref().map_or_else(|| json!({}), |c| json!({"cursor": c}));
            let result = self.request("tools/list", params, STARTUP)?;
            tools.extend(result["tools"].as_array().cloned().unwrap_or_default());
            cursor = result["nextCursor"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }
}

/// Servidores en marcha y las herramientas que ofrecen.
#[derive(Default)]
pub struct Servers {
    running: Vec<Running>,
    pub tools: Vec<Tool>,
    /// Servidores que no arrancaron, con el motivo.
    pub failures: Vec<String>,
}

impl Servers {
    pub fn start(configs: Vec<ServerConfig>) -> Self {
        let mut servers = Self::default();
        for config in configs.into_iter().take(MAX_SERVERS) {
            let started = Running::spawn(&config).and_then(|mut running| {
                running.initialize()?;
                let tools = running.list_tools()?;
                Ok((running, tools))
            });
            match started {
                Ok((running, tools)) => servers.add(running, &tools),
                Err(error) => servers.failures.push(format!("{}: {error}", config.name)),
            }
        }
        servers
    }

    fn add(&mut self, running: Running, tools: &[Value]) {
        let server = self.running.len();
        for tool in tools {
            let Some(name) = tool["name"].as_str().filter(|n| !n.is_empty()) else { continue };
            if self.tools.len() >= MAX_TOOLS {
                break;
            }
            let mut qualified: String = format!("mcp_{}_{}", sanitize(&running.name), sanitize(name)).chars().take(60).collect();
            if self.tools.iter().any(|t| t.qualified == qualified) {
                qualified = format!("{qualified}_{}", self.tools.len());
            }
            let schema = tool["inputSchema"]
                .as_object()
                .filter(|o| o.get("type").and_then(Value::as_str) == Some("object"))
                .map_or_else(|| json!({"type": "object", "properties": {}}), |o| Value::Object(o.clone()));
            self.tools.push(Tool {
                server,
                qualified,
                name: name.to_owned(),
                description: tool["description"].as_str().unwrap_or("").chars().take(500).collect(),
                schema,
            });
        }
        self.running.push(running);
    }

    pub fn find(&self, qualified: &str) -> Option<usize> {
        self.tools.iter().position(|t| t.qualified == qualified)
    }

    /// Nombre del servidor de una herramienta, para mostrarlo al pedir permiso.
    pub fn server_name(&self, tool: usize) -> Option<&str> {
        let server = self.tools.get(tool)?.server;
        self.running.get(server).map(|r| r.name.as_str())
    }

    /// Esquemas en el formato de herramientas de Ollama.
    pub fn schemas(&self) -> Vec<Value> {
        self.tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.qualified, "description": t.description, "parameters": t.schema}}))
            .collect()
    }

    pub fn call(&mut self, tool: usize, arguments: &Value) -> Result<String, String> {
        let Some(info) = self.tools.get(tool).cloned() else { return Err("Herramienta desconocida".into()) };
        let running = self.running.get_mut(info.server).ok_or("Servidor desconocido")?;
        let arguments = if arguments.is_object() { arguments.clone() } else { json!({}) };
        let result = running.request("tools/call", json!({"name": info.name, "arguments": arguments}), CALL)?;
        let text = result["content"]
            .as_array()
            .map(|parts| {
                parts
                    .iter()
                    .map(|part| match (part["type"].as_str(), part["text"].as_str()) {
                        (Some("text"), Some(text)) => text.to_owned(),
                        (kind, _) => format!("[contenido {} omitido]", kind.unwrap_or("desconocido")),
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        if result["isError"].as_bool() == Some(true) { Err(text) } else { Ok(text) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_configuracion_de_servidores() {
        let text = r#"{"mcpServers":{
            "buscar":{"command":"npx","args":["-y","paquete"],"env":{"CLAVE":"x","N":3}},
            "apagado":{"command":"x","disabled":true},
            "sin_orden":{"args":[]}
        }}"#;
        let servers = parse_config(text).unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name, "buscar");
        assert_eq!(servers[0].args, ["-y", "paquete"]);
        assert_eq!(servers[0].env.len(), 1, "solo valores de texto");
        assert_eq!(parse_config(r#"{"servers":{"a":{"command":"b"}}}"#).unwrap().len(), 1);
        assert!(parse_config("{}").unwrap().is_empty());
        assert!(parse_config("no json").is_err());
    }

    #[test]
    fn nombres_para_el_modelo() {
        assert_eq!(sanitize("mi servidor.v2"), "mi_servidor_v2");
        assert!(resolve("/no/existe").is_none());
        assert!(resolve("sh").is_some());
    }

    #[cfg(unix)]
    const FAKE: &str = r#"
import sys, json
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    method = m["method"]
    if method == "initialize":
        r = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "falso", "version": "1"}}
    elif method == "tools/list":
        r = {"tools": [{"name": "eco", "description": "Devuelve el texto", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}, {"name": "falla", "inputSchema": {}}]}
    elif method == "tools/call":
        if m["params"]["name"] == "falla":
            r = {"content": [{"type": "text", "text": "roto"}], "isError": True}
        else:
            r = {"content": [{"type": "text", "text": "eco: " + m["params"]["arguments"].get("text", "")}, {"type": "image"}]}
    else:
        r = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}) + "\n")
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}) + "\n")
    sys.stdout.flush()
"#;

    #[cfg(unix)]
    #[test]
    fn habla_con_un_servidor_de_verdad() {
        let config = ServerConfig { name: "falso".into(), command: "python3".into(), args: vec!["-c".into(), FAKE.into()], env: BTreeMap::new() };
        let broken = ServerConfig { name: "roto".into(), command: "no-existe-este-programa".into(), args: vec![], env: BTreeMap::new() };
        let mut servers = Servers::start(vec![broken, config]);
        assert_eq!(servers.failures.len(), 1, "{:?}", servers.failures);
        assert!(servers.failures[0].starts_with("roto: "));
        let names: Vec<_> = servers.tools.iter().map(|t| t.qualified.as_str()).collect();
        assert_eq!(names, ["mcp_falso_eco", "mcp_falso_falla"]);
        let schemas = servers.schemas();
        assert_eq!(schemas[0]["function"]["parameters"]["properties"]["text"]["type"], "string");
        assert_eq!(schemas[1]["function"]["parameters"]["type"], "object", "un esquema ausente se completa");
        let eco = servers.find("mcp_falso_eco").unwrap();
        assert_eq!(servers.server_name(eco), Some("falso"));
        let answer = servers.call(eco, &json!({"text": "hola"})).unwrap();
        assert_eq!(answer, "eco: hola\n[contenido image omitido]");
        let fails = servers.find("mcp_falso_falla").unwrap();
        assert_eq!(servers.call(fails, &json!({})), Err("roto".into()));
        assert!(servers.call(99, &json!({})).is_err());
    }
}
