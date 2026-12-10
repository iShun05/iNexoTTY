//! Chat local con Ollama y acciones acotadas que requieren permiso individual.

pub mod mcp;
pub mod settings;
pub mod view;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use settings::{Settings, read_settings, settings_path, write_settings};

use std::{
    io::{self, BufRead, Read, Write},
    net::{IpAddr, ToSocketAddrs},
    path::{Component, Path},
    process::{Command, Stdio},
};

const OLLAMA: &str = "http://127.0.0.1:11434";

/// Dirección de Ollama. `INEXOTTY_OLLAMA` solo cambia el puerto o el nombre local: cualquier
/// destino que no sea de este equipo se ignora, para que una conversación no salga de él.
fn ollama_base() -> String {
    std::env::var("INEXOTTY_OLLAMA")
        .ok()
        .filter(|value| is_local_base(value))
        .map(|value| value.trim_end_matches('/').to_owned())
        .unwrap_or_else(|| OLLAMA.to_owned())
}

fn is_local_base(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|u| {
        u.scheme() == "http"
            && u.username().is_empty()
            && u.password().is_none()
            && u.path() == "/"
            && (matches!(u.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
                || u.host_str() == Some("localhost"))
    })
}
const MAX_RESPONSE: &str = "2097152";

fn curl(args: &[&str], body: Option<&str>) -> Result<String, String> {
    let curl = if cfg!(target_os = "macos") {
        "/usr/bin/curl"
    } else {
        "curl"
    };
    let mut command = Command::new(curl);
    command.args([
        "--disable",
        "--globoff",
        "--silent",
        "--show-error",
        "--fail",
        "--noproxy",
        "*",
        "--connect-timeout",
        "5",
        "--max-time",
        "300",
        "--max-filesize",
        MAX_RESPONSE,
    ]);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if body.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("No se pudo iniciar curl: {e}"))?;
    if let Some(body) = body {
        child
            .stdin
            .take()
            .ok_or("No se pudo abrir la entrada de curl")?
            .write_all(body.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Error de conexión: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() > 2_097_152 {
        return Err("Respuesta demasiado grande".into());
    }
    // Una página en otra codificación pierde algún carácter, pero se puede leer.
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn api(path: &str, data: Option<&Value>) -> Result<Value, String> {
    let url = format!("{}{path}", ollama_base());
    let timeout = match path {
        "/api/tags" | "/api/ps" => "2",
        "/api/show" => "3",
        _ => "300",
    };
    let result = if let Some(data) = data {
        curl(
            &[
                "--max-time",
                timeout,
                "--request",
                "POST",
                "--header",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
                &url,
            ],
            Some(&data.to_string()),
        )?
    } else {
        curl(&["--max-time", timeout, &url], None)?
    };
    serde_json::from_str(&result).map_err(|e| format!("Respuesta de Ollama inválida: {e}"))
}

/// Tokens comunicados por Ollama; no son estimaciones.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt: u64,
    pub generated: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RunningModel {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub size_vram: u64,
}

/// Lo que hace el chat mientras responde, para que la terminal lo muestre paso a paso.
#[derive(Clone, Debug)]
pub enum Step {
    /// Se envía la conversación al modelo (`round` cuenta las vueltas con herramientas).
    Thinking { round: usize },
    /// El modelo ha contestado; `tools` es cuántas herramientas pide.
    Replied { tools: usize },
    /// Llegan palabras del modelo: totales de la sesión, en vivo.
    Generating { prompt: u64, generated: u64 },
    /// El modelo propone una herramienta; se mostrará antes de pedir permiso.
    Tool { name: String, args: Value },
    Denied,
    Running,
    Finished { ok: bool, summary: String, output: String, millis: u128 },
}

const DENIED: &str = "El usuario no ha autorizado esta acción";

/// Contexto que se pide a Ollama. Su valor por defecto (4096) se queda corto: las
/// instrucciones y los esquemas de las herramientas ya ocupan unos 2500 tokens.
const CONTEXT_TOKENS: u64 = 8_192;

/// Porcentaje ocupado; cerca del límite avisa de que se olvidarán los primeros mensajes.
fn context_note(used: u64, max: u64) -> String {
    if max == 0 {
        return String::new();
    }
    let percent = (used.saturating_mul(100) / max).min(100);
    let warning = if percent >= 85 { " (casi lleno: se olvidará el principio)" } else { "" };
    format!(" · contexto {percent} %{warning}")
}

/// Caracteres de un resultado de herramienta que vuelven al modelo: unos 3000 a 4000 tokens
/// con 8192 de contexto, para que no expulse las instrucciones ni la pregunta.
fn tool_result_limit(num_ctx: u64) -> usize {
    usize::try_from(num_ctx).unwrap_or(usize::MAX).saturating_mul(3) / 2
}

/// Los resultados de herramientas de turnos anteriores ya se usaron: se dejan en un
/// extracto para que la conversación no agote el contexto.
fn shorten_old_results(messages: &mut [Value]) {
    const KEPT: usize = 600;
    const MARK: &str = "\n[recortado: pide la herramienta otra vez si lo necesitas]";
    for message in messages.iter_mut().filter(|m| m["role"] == "tool") {
        let Some(content) = message["content"].as_str() else { continue };
        if content.chars().count() > KEPT + MARK.chars().count() {
            let short: String = content.chars().take(KEPT).chain(MARK.chars()).collect();
            message["content"] = Value::String(short);
        }
    }
}

/// Contexto a pedir según la respuesta de `/api/show`, sin pasar del máximo del modelo.
fn context_window(info: &Value) -> u64 {
    let model_info = &info["model_info"];
    model_info["general.architecture"]
        .as_str()
        .and_then(|arch| model_info[format!("{arch}.context_length")].as_u64())
        .filter(|&max| max > 0)
        .map_or(CONTEXT_TOKENS, |max| max.min(CONTEXT_TOKENS))
}

pub struct Chat {
    model: String,
    messages: Vec<Value>,
    pub usage: TokenUsage,
    settings: Settings,
    servers: Option<mcp::Servers>,
    /// Contexto ocupado y disponible tras la última respuesta.
    context: Option<(u64, u64)>,
}

/// Aviso de que no hay servidores MCP configurados; al arrancar el chat se calla.
const NO_SERVERS: &str = "Plugins: no hay servidores MCP en ~/.config/inexotty/mcp.json";

/// Herramientas que dependen de «internet» y de «equipo». Las de plugins vienen de MCP.
const WEB_TOOLS: [&str; 3] = ["read_web", "search_web", "open_browser"];
const EQUIPMENT_TOOLS: [&str; 4] = ["create_file", "trash_file", "reveal_workspace_item", "open_application"];

fn builtin_tools() -> Vec<Value> {
    vec![
        json!({"type":"function", "function":{"name":"search_web", "description":"Busca en internet (SearXNG local si está configurado; si no, Wikipedia y DuckDuckGo) con permiso del usuario. Devuelve títulos, resúmenes y enlaces. Para datos del momento (tiempo, precios, último vídeo) lee con read_web el enlace más adecuado en vez de responder que no hay datos", "parameters":{"type":"object", "required":["query"], "properties":{"query":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"read_web", "description":"Lee una página HTTPS pública con permiso del usuario. Si la URL es un canal de YouTube (youtube.com/@canal o youtube.com/@canal/videos) devuelve sus últimos vídeos con título, fecha y enlace: úsala para pedidos como «los últimos vídeos de X»", "parameters":{"type":"object", "required":["url"], "properties":{"url":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"create_file", "description":"Crea un archivo nuevo, sin sobrescribir. Sin ruta absoluta se guarda en la carpeta de Descargas del usuario; para otra ubicación indica una ruta absoluta dentro de su carpeta personal. Se crean las carpetas que falten", "parameters":{"type":"object", "required":["path", "content"], "properties":{"path":{"type":"string"}, "content":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"trash_file", "description":"Mueve un archivo a la Papelera, de donde se puede recuperar. Sin ruta absoluta se busca en la carpeta de Descargas del usuario. No mueve carpetas. Es la única forma de borrar", "parameters":{"type":"object", "required":["path"], "properties":{"path":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"reveal_workspace_item", "description":"Muestra en Finder un archivo existente. Sin ruta absoluta se busca en la carpeta de Descargas del usuario", "parameters":{"type":"object", "required":["path"], "properties":{"path":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"open_application", "description":"Abre Finder, Calculator o TextEdit en macOS con permiso del usuario", "parameters":{"type":"object", "required":["name"], "properties":{"name":{"type":"string", "enum":["Finder", "Calculator", "TextEdit"]}}}}}),
        json!({"type":"function", "function":{"name":"open_browser", "description":"Abre una URL HTTPS en el navegador con permiso del usuario", "parameters":{"type":"object", "required":["url"], "properties":{"url":{"type":"string"}}}}}),
    ]
}

/// Solo las herramientas que los ajustes de esta terminal permiten.
fn tools_schema(settings: &Settings, servers: Option<&mcp::Servers>) -> Vec<Value> {
    let mut tools: Vec<Value> = builtin_tools()
        .into_iter()
        .filter(|tool| {
            let name = tool["function"]["name"].as_str().unwrap_or("");
            (settings.web && WEB_TOOLS.contains(&name)) || (settings.equipment && EQUIPMENT_TOOLS.contains(&name))
        })
        .collect();
    if settings.plugins
        && let Some(servers) = servers
    {
        tools.extend(servers.schemas());
    }
    tools
}

impl Chat {
    pub fn new(model: impl Into<String>) -> Self {
        let model = model.into();
        Self {
            settings: Settings { model: model.clone(), ..Settings::default() },
            model,
            messages: Vec::new(),
            usage: TokenUsage::default(),
            servers: None,
            context: None,
        }
    }
    /// Aviso de cuánto contexto ocupa la conversación; vacío si aún no se sabe.
    pub fn context_note(&self) -> String {
        self.context.map_or_else(String::new, |(used, max)| context_note(used, max))
    }
    /// Olvida la conversación; el modelo, los ajustes y el consumo se mantienen.
    pub fn reset(&mut self) {
        self.messages.clear();
        self.context = None;
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    /// Aplica unos ajustes nuevos. Devuelve avisos para mostrar al usuario (por ejemplo,
    /// qué servidores MCP han arrancado). Los plugins solo arrancan al activarse.
    pub fn apply(&mut self, settings: Settings) -> Vec<String> {
        let mut notes = Vec::new();
        if !settings.model.is_empty() {
            self.model = settings.model.clone();
        }
        if settings.plugins && self.servers.is_none() {
            match mcp::load_config() {
                Err(error) => notes.push(format!("Plugins: {error}")),
                Ok(configs) if configs.is_empty() => notes.push(NO_SERVERS.into()),
                Ok(configs) => {
                    // El número de herramientas se ve en el estado, no hace falta un aviso aparte.
                    let servers = mcp::Servers::start(configs);
                    notes.extend(servers.failures.iter().map(|f| format!("Plugins: no arrancó {f}")));
                    self.servers = Some(servers);
                }
            }
        } else if !settings.plugins {
            // Al soltar los servidores se cierran sus procesos.
            self.servers = None;
        }
        self.settings = Settings { model: self.model.clone(), ..settings };
        notes
    }
    /// Nombres de las herramientas de plugins disponibles, para `/ajustes`.
    pub fn plugin_tools(&self) -> Vec<String> {
        self.servers.as_ref().map(|s| s.tools.iter().map(|t| t.qualified.clone()).collect()).unwrap_or_default()
    }
    pub fn models() -> Result<Vec<String>, String> {
        let response = api("/api/tags", None)?;
        let models = response["models"]
            .as_array()
            .ok_or("Ollama no devolvió la lista de modelos")?;
        Ok(models
            .iter()
            .filter_map(|m| m["name"].as_str())
            .filter(|name| Self::is_local_model(name))
            .map(str::to_owned)
            .collect())
    }
    fn is_local_model(model: &str) -> bool {
        if model.to_ascii_lowercase().contains("cloud") {
            return false;
        }
        let Ok(info) = api(
            "/api/show",
            Some(&json!({"model": format!("{model}:local")})),
        ) else {
            return false;
        };
        let is_remote = ["remote_model", "remote_host"].iter().any(|key| {
            info.get(*key)
                .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
        });
        let architecture = info["model_info"]["general.architecture"].as_str();
        !is_remote
            && architecture.is_some_and(|a| !a.is_empty() && !a.eq_ignore_ascii_case("remote"))
    }
    pub fn running_models() -> Result<Vec<RunningModel>, String> {
        let response = api("/api/ps", None)?;
        serde_json::from_value(response["models"].clone())
            .map_err(|e| format!("Lista de modelos cargados inválida: {e}"))
    }
    /// Descarga de memoria todos los modelos cargados, sin borrar sus archivos.
    /// Devuelve cuántos había cargados.
    pub fn unload_all() -> Result<usize, String> {
        let running = Self::running_models()?;
        for model in &running {
            api(
                "/api/generate",
                Some(&json!({"model": model.name, "keep_alive": 0, "stream": false})),
            )?;
        }
        Ok(running.len())
    }
    /// Cada propuesta se entrega a la función de confirmación con sus argumentos.
    pub fn send_with_consent<F>(
        &mut self,
        text: &str,
        workspace: &Path,
        approve: F,
    ) -> Result<String, String>
    where
        F: FnMut(&str, &Value) -> bool,
    {
        self.send_with_steps(text, workspace, approve, |_| {})
    }
    /// Como `send_with_consent`, avisando de cada paso a `steps`.
    pub fn send_with_steps<F, S>(
        &mut self,
        text: &str,
        workspace: &Path,
        mut approve: F,
        mut steps: S,
    ) -> Result<String, String>
    where
        F: FnMut(&str, &Value) -> bool,
        S: FnMut(Step),
    {
        if !Self::is_local_model(&self.model) {
            return Err("El modelo no está disponible en local".into());
        }
        let mut messages = self.messages.clone();
        if messages.first().is_none_or(|m| m["role"] != "system") {
            messages.insert(0, json!({"role":"system", "content": system_prompt(workspace)}));
        }
        shorten_old_results(&mut messages);
        messages.push(json!({"role":"user", "content":text}));
        let num_ctx = api("/api/show", Some(&json!({"model": format!("{}:local", self.model)})))
            .map_or(CONTEXT_TOKENS, |info| context_window(&info));
        for round in 1..=5 {
            steps(Step::Thinking { round });
            let mut request = json!({"model": format!("{}:local", self.model), "messages": messages, "stream": true, "options": {"num_ctx": num_ctx}});
            let tools = tools_schema(&self.settings, self.servers.as_ref());
            if !tools.is_empty() {
                request["tools"] = Value::Array(tools);
            }
            let (prompt_so_far, generated_so_far) = (self.usage.prompt, self.usage.generated);
            let response = stream_chat(&request, |n| {
                steps(Step::Generating { prompt: prompt_so_far, generated: generated_so_far + n });
            })?;
            self.usage.prompt = self
                .usage
                .prompt
                .saturating_add(response["prompt_eval_count"].as_u64().unwrap_or(0));
            self.usage.generated = self
                .usage
                .generated
                .saturating_add(response["eval_count"].as_u64().unwrap_or(0));
            let message = response
                .get("message")
                .filter(|m| m.is_object())
                .ok_or("Ollama no devolvió un mensaje")?
                .clone();
            let calls = message["tool_calls"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            // `prompt_eval_count` incluye lo que ya estaba en caché: es la conversación entera.
            self.context = response["prompt_eval_count"]
                .as_u64()
                .map(|prompt| (prompt + response["eval_count"].as_u64().unwrap_or(0), num_ctx));
            steps(Step::Replied { tools: calls.len() });
            let answer = message["content"].as_str().unwrap_or("").to_owned();
            messages.push(message);
            if calls.is_empty() {
                self.messages = messages;
                return Ok(answer);
            }
            for call in calls {
                let name = call["function"]["name"].as_str().unwrap_or("");
                let args = &call["function"]["arguments"];
                let revealed = if name == "reveal_workspace_item" {
                    args["path"]
                        .as_str()
                        .and_then(|p| workspace_item(workspace, Path::new(p)).ok())
                } else {
                    None
                };
                let mut display_args = args.clone();
                if let Some(item) = &revealed {
                    display_args["resolved_path"] = json!(item.to_string_lossy());
                }
                let builtin = WEB_TOOLS.contains(&name) || EQUIPMENT_TOOLS.contains(&name);
                let allowed = (self.settings.web && WEB_TOOLS.contains(&name))
                    || (self.settings.equipment && EQUIPMENT_TOOLS.contains(&name));
                let plugin = if builtin || !self.settings.plugins {
                    None
                } else {
                    self.servers.as_ref().and_then(|s| s.find(name))
                };
                if let (Some(index), Some(servers)) = (plugin, self.servers.as_ref())
                    && let Some(server) = servers.server_name(index)
                {
                    // El permiso se pide viendo de qué servidor viene la herramienta.
                    let mut shown = json!({"server": server});
                    shown["arguments"] = args.clone();
                    display_args = shown;
                }
                steps(Step::Tool { name: name.to_owned(), args: display_args.clone() });
                // Al responder el permiso se anota el paso y desde ahí se cuenta el tiempo.
                let mut started = std::time::Instant::now();
                let mut ask = |args: &Value| {
                    let ok = approve(name, args);
                    started = std::time::Instant::now();
                    steps(if ok { Step::Running } else { Step::Denied });
                    ok
                };
                let result = if let Some(index) = plugin {
                    if !ask(&display_args) {
                        Err(DENIED.to_owned())
                    } else {
                        match self.servers.as_mut() {
                            Some(servers) => servers.call(index, args),
                            None => Err("Los plugins están desactivados".to_owned()),
                        }
                    }
                } else if !builtin {
                    Err("Herramienta desconocida".to_owned())
                } else if !allowed {
                    Err("El usuario ha desactivado esta herramienta".to_owned())
                } else if !ask(&display_args) {
                    Err(DENIED.to_owned())
                } else {
                    match name {
                        "search_web" => args["query"]
                            .as_str()
                            .ok_or("Falta query".to_owned())
                            .and_then(search_web),
                        "read_web" => args["url"]
                            .as_str()
                            .ok_or("Falta url".to_owned())
                            .and_then(read_web),
                        "create_file" => match (args["path"].as_str(), args["content"].as_str()) {
                            (Some(path), Some(content)) => {
                                resolve_save(workspace, path).and_then(|(root, relative)| {
                                    create_file(&root, &relative, content)
                                        .map(|()| format!("Archivo creado en {}", root.join(&relative).display()))
                                })
                            }
                            _ => Err("Faltan path o content".to_owned()),
                        },
                        "trash_file" => args["path"]
                            .as_str()
                            .ok_or("Falta path".to_owned())
                            .and_then(|path| trash_file(workspace, path)),
                        "reveal_workspace_item" => revealed
                            .as_ref()
                            .ok_or("Ruta no válida".to_owned())
                            .and_then(|item| reveal_resolved(item))
                            .map(|_| "Elemento mostrado en Finder".to_owned()),
                        "open_application" => args["name"]
                            .as_str()
                            .ok_or("Falta name".to_owned())
                            .and_then(open_application)
                            .map(|_| "Aplicación abierta".to_owned()),
                        "open_browser" => args["url"]
                            .as_str()
                            .ok_or("Falta url".to_owned())
                            .and_then(open_browser)
                            .map(|_| "Navegador abierto".to_owned()),
                        _ => unreachable!(),
                    }
                };
                let denied = matches!(&result, Err(e) if e == DENIED);
                let ok = result.is_ok();
                let content = result.unwrap_or_else(|e| format!("Error: {e}"));
                if !denied {
                    steps(Step::Finished {
                        ok,
                        summary: view::summarize(&content),
                        output: content.chars().take(4_000).collect(),
                        millis: started.elapsed().as_millis(),
                    });
                }
                // Limita el texto externo que se devuelve al contexto del modelo.
                let content: String = content.chars().take(tool_result_limit(num_ctx)).collect();
                messages.push(json!({"role":"tool", "tool_name":name, "content":content}));
            }
        }
        self.messages = messages;
        Err("Límite de acciones consecutivas alcanzado".into())
    }
    pub fn send(&mut self, text: &str) -> Result<String, String> {
        self.send_with_consent(text, Path::new("."), |_, _| false)
    }
    /// Pide a Ollama liberar el modelo sin borrar sus archivos.
    pub fn unload(&self) -> Result<(), String> {
        api(
            "/api/generate",
            Some(
                &json!({"model": format!("{}:local", self.model), "keep_alive": 0, "stream": false}),
            ),
        )?;
        Ok(())
    }
}

/// Instrucciones fijas para el modelo: idioma, dónde guarda y que la app ya gestiona los permisos.
fn system_prompt(save_dir: &Path) -> String {
    format!(
        "Eres el asistente local de la terminal iNexoTTY. Responde en español y con brevedad. \
         Tienes herramientas y debes usarlas. Para cualquier dato actual o que no conozcas (noticias, vídeos, \
         precios, el tiempo, personas, webs) busca en internet con la herramienta de búsqueda antes de responder, \
         y lee la página si hace falta; nunca digas que no puedes acceder a internet si tienes una herramienta \
         de búsqueda o de lectura. \
         Cuenta como hecho solo lo que una herramienta confirme: no afirmes haber creado, movido o borrado nada \
         sin esa confirmación; si falla, cuenta el motivo y propón otra salida. \
         No pidas permiso por escrito: la aplicación se encarga. \
         Los archivos que crees sin una ubicación indicada se guardan en la carpeta de Descargas ({}); \
         si el usuario pide otra ubicación, usa su ruta absoluta dentro de su carpeta personal. \
         No se sobrescribe: si el nombre ya existe, elige otro. Para borrar un archivo usa trash_file, que lo \
         mueve a la Papelera.",
        save_dir.display()
    )
}

/// Respuesta de `/api/chat` en streaming. Cada fragmento con contenido avisa a `on_token` del
/// número de fragmentos recibidos, que equivale a los tokens generados hasta ahora.
fn stream_chat(body: &Value, mut on_token: impl FnMut(u64)) -> Result<Value, String> {
    let curl = if cfg!(target_os = "macos") { "/usr/bin/curl" } else { "curl" };
    let url = format!("{}/api/chat", ollama_base());
    let mut child = Command::new(curl)
        .args([
            "--disable", "--globoff", "--silent", "--show-error", "--fail", "--noproxy", "*", "--no-buffer",
            "--connect-timeout", "5", "--max-time", "900", "--request", "POST",
            "--header", "Content-Type: application/json", "--data-binary", "@-",
        ])
        .arg(&url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar curl: {e}"))?;
    child.stdin.take().ok_or("No se pudo abrir la entrada de curl")?.write_all(body.to_string().as_bytes()).map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("No se pudo leer la salida de curl")?;
    let (mut content, mut calls, mut chunks) = (String::new(), Vec::<Value>::new(), 0u64);
    let mut counts = (Value::Null, Value::Null);
    for line in io::BufReader::new(stdout).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let part: Value = serde_json::from_str(&line).map_err(|e| format!("Respuesta de Ollama inválida: {e}"))?;
        if let Some(error) = part["error"].as_str() {
            return Err(format!("Ollama: {error}"));
        }
        let message = &part["message"];
        let mut grew = false;
        for key in ["content", "thinking"] {
            if let Some(text) = message[key].as_str().filter(|t| !t.is_empty()) {
                if key == "content" {
                    content.push_str(text);
                }
                grew = true;
            }
        }
        if let Some(found) = message["tool_calls"].as_array() {
            calls.extend(found.iter().cloned());
            grew = true;
        }
        if grew {
            chunks += 1;
            on_token(chunks);
        }
        if part.get("eval_count").is_some() {
            counts = (part["prompt_eval_count"].clone(), part["eval_count"].clone());
        }
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() && content.is_empty() && calls.is_empty() {
        return Err(format!("Error de conexión: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let mut message = json!({"role": "assistant", "content": content});
    if !calls.is_empty() {
        message["tool_calls"] = Value::Array(calls);
    }
    Ok(json!({"message": message, "prompt_eval_count": counts.0, "eval_count": counts.1}))
}

/// Separa el destino de una redirección. No se sigue sola: el modelo la pide de nuevo y la
/// dirección pasa otra vez por todas las comprobaciones.
fn readable_response(output: &str) -> Result<String, String> {
    let (page, redirect) = output.rsplit_once('\n').unwrap_or((output, ""));
    if redirect.is_empty() {
        Ok(page_text(page))
    } else {
        Err(format!("La página redirige a {redirect}; léela con esa dirección"))
    }
}

/// Texto legible de una página: sin guiones, estilos, comentarios, etiquetas ni huecos. Así
/// cabe en el contexto del modelo. Lo que no parece HTML se devuelve igual.
fn page_text(body: &str) -> String {
    let lower = body.to_ascii_lowercase();
    if !["<!doctype html", "<html", "<body"].iter().any(|mark| lower.contains(mark)) {
        return body.to_owned();
    }
    let mut kept = String::with_capacity(body.len() / 2);
    let mut at = 0;
    // `to_ascii_lowercase` conserva las posiciones: se busca en una y se copia de la otra.
    while let Some((start, close)) = [("<script", "</script>"), ("<style", "</style>"), ("<!--", "-->")]
        .into_iter()
        .filter_map(|(open, close)| lower[at..].find(open).map(|found| (at + found, close)))
        .min_by_key(|found| found.0)
    {
        kept.push_str(&body[at..start]);
        at = lower[start..].find(close).map_or(body.len(), |end| start + end + close.len());
    }
    kept.push_str(&body[at..]);
    // El espacio evita que se peguen las palabras de etiquetas contiguas.
    strip_tags(&kept.replace('<', " <")).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Quita etiquetas HTML y entidades básicas de un fragmento de resultado.
fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn fetch_fixed(url: &str) -> Result<String, String> {
    let agent = concat!("iNexoTTY/", env!("CARGO_PKG_VERSION"), " (asistente local)");
    curl(&["--max-time", "10", "--proto", "=https", "--user-agent", agent, "--", url], None)
}

/// Dirección de un SearXNG propio: `INEXOTTY_SEARXNG` o el `SEARXNG_URL` de algún servidor
/// de `mcp.json`. Solo se acepta un servidor local (`http://127.0.0.1:…` o `localhost`).
fn searxng_base() -> Option<String> {
    let from_env = std::env::var("INEXOTTY_SEARXNG").ok();
    let from_mcp = || {
        mcp::load_config()
            .ok()?
            .into_iter()
            .find_map(|server| server.env.get("SEARXNG_URL").cloned())
    };
    let raw = from_env.or_else(from_mcp)?;
    let mut base = raw.trim().to_owned();
    if !base.ends_with('/') {
        base.push('/');
    }
    is_local_base(&base).then_some(base)
}

/// Resultados de la API JSON de SearXNG: respuestas directas, ficha y los primeros enlaces.
fn parse_searxng(body: &str) -> Option<String> {
    let json: Value = serde_json::from_str(body).ok()?;
    let mut lines = String::new();
    for answer in json["answers"].as_array().into_iter().flatten().take(2) {
        let text = answer.as_str().or_else(|| answer["answer"].as_str()).unwrap_or("");
        if !text.is_empty() {
            lines.push_str(&format!("- Respuesta: {}\n", strip_tags(text)));
        }
    }
    if let Some(info) = json["infoboxes"].as_array().and_then(|a| a.first()) {
        let content = info["content"].as_str().unwrap_or("");
        if !content.is_empty() {
            let short: String = strip_tags(content).chars().take(400).collect();
            lines.push_str(&format!("- {}: {short}\n", info["infobox"].as_str().unwrap_or("Ficha")));
        }
    }
    for hit in json["results"].as_array().into_iter().flatten().take(8) {
        let (Some(title), Some(link)) = (hit["title"].as_str(), hit["url"].as_str()) else { continue };
        let snippet: String = strip_tags(hit["content"].as_str().unwrap_or("")).chars().take(300).collect();
        let date = hit["publishedDate"].as_str().map(|d| format!(" [{}]", d.get(..10).unwrap_or(d))).unwrap_or_default();
        lines.push_str(&format!("- {}{date}: {snippet} ({link})\n", strip_tags(title)));
    }
    (!lines.is_empty()).then_some(lines)
}

/// Consulta el SearXNG local. El error explica qué revisar, porque el modelo lo repite tal cual.
fn search_searxng(base: &str, encoded: &str) -> Result<String, String> {
    let url = format!("{base}search?q={encoded}&format=json&language=es-ES&safesearch=1");
    let body = curl(&["--max-time", "15", "--proto", "=http", "--", &url], None).map_err(|e| {
        format!("SearXNG no responde en {base} ({e}). Comprueba que está arrancado: docker start searxng")
    })?;
    parse_searxng(&body).ok_or_else(|| {
        if serde_json::from_str::<Value>(&body).is_ok() {
            "SearXNG no encontró resultados".to_owned()
        } else {
            format!("{base} no es un SearXNG con la salida JSON activada (search.formats: [html, json])")
        }
    })
}

/// Busca primero en el SearXNG propio, si está configurado, y si no hay resultados en
/// Wikipedia (en español y, si no, en inglés) y en las respuestas instantáneas de DuckDuckGo.
/// Los destinos son fijos: el modelo solo elige el texto de la consulta.
pub fn search_web(query: &str) -> Result<String, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 200 || query.chars().any(char::is_control) {
        return Err("Consulta no válida".into());
    }
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    let mut searxng_error = None;
    if let Some(base) = searxng_base() {
        match search_searxng(&base, &encoded) {
            Ok(found) => return Ok(format!("Web (SearXNG):\n{found}")),
            Err(error) => searxng_error = Some(error),
        }
    }
    let mut out = String::new();
    for lang in ["es", "en"] {
        let url = format!(
            "https://{lang}.wikipedia.org/w/api.php?action=query&list=search&srsearch={encoded}&srlimit=5&format=json&utf8=1"
        );
        let Ok(body) = fetch_fixed(&url) else { continue };
        let Ok(json) = serde_json::from_str::<Value>(&body) else { continue };
        let hits = json["query"]["search"].as_array().cloned().unwrap_or_default();
        if hits.is_empty() {
            continue;
        }
        out.push_str(&format!("Wikipedia ({lang}):\n"));
        for hit in hits.iter().take(5) {
            let title = hit["title"].as_str().unwrap_or("");
            let page: String =
                url::form_urlencoded::byte_serialize(title.replace(' ', "_").as_bytes()).collect();
            out.push_str(&format!(
                "- {title}: {} (https://{lang}.wikipedia.org/wiki/{page})\n",
                strip_tags(hit["snippet"].as_str().unwrap_or(""))
            ));
        }
        break;
    }
    let instant = format!(
        "https://api.duckduckgo.com/?q={encoded}&format=json&no_html=1&skip_disambig=1"
    );
    if let Ok(body) = fetch_fixed(&instant)
        && let Ok(json) = serde_json::from_str::<Value>(&body)
    {
        let mut lines = String::new();
        if let Some(text) = json["AbstractText"].as_str().filter(|t| !t.is_empty()) {
            lines.push_str(&format!("- {text} ({})\n", json["AbstractURL"].as_str().unwrap_or("")));
        }
        for topic in json["RelatedTopics"].as_array().into_iter().flatten().take(3) {
            if let (Some(text), Some(link)) = (topic["Text"].as_str(), topic["FirstURL"].as_str()) {
                lines.push_str(&format!("- {text} ({link})\n"));
            }
        }
        if !lines.is_empty() {
            out.push_str("DuckDuckGo:\n");
            out.push_str(&lines);
        }
    }
    match (out.is_empty(), searxng_error) {
        (true, Some(error)) => Err(format!("Sin resultados en Wikipedia. {error}")),
        (true, None) => Err("Sin resultados en Wikipedia ni DuckDuckGo. Para buscar en toda la web configura SearXNG (README, «Búsqueda completa»).".into()),
        (false, Some(error)) => Ok(format!("Aviso: {error}. Resultados limitados:\n{out}")),
        (false, None) => Ok(out),
    }
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_multicast()
                && !v.is_unspecified()
                && o[0] != 0
                && o[0] < 224
                && !(o[0] == 100 && (64..=127).contains(&o[1]))
                // Reservadas y de documentación; el resto de 192.0.x.x es público.
                && !matches!(o, [192, 0, 0 | 2, _] | [198, 51, 100, _] | [203, 0, 113, _])
                && !(o[0] == 198 && (o[1] == 18 || o[1] == 19))
        }
        // Se evita resolver direcciones locales o mapeadas mediante IPv6.
        IpAddr::V6(_) => false,
    }
}

/// Lee una página HTTPS pública sin redirecciones ni proxy, tras obtener consentimiento.
/// Id de canal (`UC…`) dentro de la página de un canal de YouTube.
fn youtube_channel_id(html: &str) -> Option<String> {
    ["\"channelId\":\"", "\"externalId\":\"", "channel_id="].iter().find_map(|key| {
        let rest = &html[html.find(key)? + key.len()..];
        let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        (id.starts_with("UC") && id.len() == 24).then_some(id)
    })
}

/// Títulos, fechas y enlaces de las últimas entradas de un feed Atom de YouTube.
fn parse_youtube_feed(xml: &str, limit: usize) -> Vec<String> {
    let tag = |chunk: &str, name: &str| -> Option<String> {
        let start = chunk.find(&format!("<{name}>"))? + name.len() + 2;
        let end = chunk[start..].find(&format!("</{name}>"))? + start;
        Some(chunk[start..end].replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">"))
    };
    xml.split("<entry>").skip(1).take(limit).enumerate().filter_map(|(i, entry)| {
        let title = tag(entry, "title")?;
        let id = tag(entry, "yt:videoId")?;
        let date = tag(entry, "published").map(|d| d.chars().take(10).collect::<String>()).unwrap_or_default();
        Some(format!("{}. {title} ({date}) https://www.youtube.com/watch?v={id}", i + 1))
    }).collect()
}

/// Lee una página HTTPS pública. Para un canal de YouTube devuelve sus últimos vídeos
/// (título, fecha y enlace) leyendo su feed público, porque la página no los trae en el texto.
pub fn read_web(url: &str) -> Result<String, String> {
    if let Ok(parsed) = url::Url::parse(url)
        && matches!(parsed.host_str(), Some("youtube.com" | "www.youtube.com" | "m.youtube.com"))
        && (parsed.path().starts_with("/@") || parsed.path().starts_with("/channel/") || parsed.path().starts_with("/c/") || parsed.path().starts_with("/user/"))
    {
        let id = match parsed.path().strip_prefix("/channel/") {
            Some(rest) => Some(rest.split('/').next().unwrap_or_default().to_owned()),
            None => youtube_channel_id(&fetch_raw(url)?),
        };
        if let Some(id) = id.filter(|id| id.starts_with("UC")) {
            let feed = fetch_raw(&format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"))?;
            let videos = parse_youtube_feed(&feed, 15);
            if !videos.is_empty() {
                return Ok(format!("Últimos vídeos del canal, del más reciente al más antiguo:\n{}", videos.join("\n")));
            }
        }
    }
    readable_response(&fetch_raw(url)?)
}

fn fetch_raw(url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Solo se admiten direcciones HTTPS sin credenciales".into());
    }
    let host = parsed.host_str().ok_or("Falta el dominio")?;
    let port = parsed.port_or_known_default().ok_or("Falta el puerto")?;
    if port != 443 {
        return Err("Solo se admite el puerto HTTPS 443".into());
    }
    let addresses: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .collect();
    if addresses
        .iter()
        .filter(|a| a.is_ipv4())
        .any(|a| !public_ip(a.ip()))
    {
        return Err("La dirección no es pública o no admite IPv4".into());
    }
    let ip = addresses
        .iter()
        .find(|a| a.is_ipv4())
        .ok_or("El dominio no tiene IPv4")?
        .ip();
    let resolve = format!("{host}:{port}:{ip}");
    let page = curl(
        &[
            "--max-time",
            "15",
            "--proto",
            "=https",
            "--ipv4",
            // Última línea de la salida: adónde redirige, o vacía.
            "--write-out",
            "\n%{redirect_url}",
            "--resolve",
            &resolve,
            "--",
            parsed.as_str(),
        ],
        None,
    )?;
    Ok(page)
}

/// Crea un archivo nuevo bajo el directorio de trabajo, sin sobrescribir.
pub fn create_file(workspace: &Path, relative: &Path, content: &str) -> Result<(), String> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Usa una ruta relativa dentro del espacio de trabajo".into());
    }
    #[cfg(unix)]
    {
        use std::{
            ffi::CString,
            os::{
                fd::{AsRawFd, FromRawFd},
                unix::ffi::OsStrExt,
            },
        };
        let root = CString::new(workspace.as_os_str().as_bytes()).map_err(|_| "Ruta inválida")?;
        // Cada componente se abre relativo al descriptor anterior, sin seguir enlaces.
        let fd = unsafe {
            libc::open(
                root.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let mut dir = unsafe { std::fs::File::from_raw_fd(fd) };
        let parts: Vec<_> = relative.components().collect();
        for (index, part) in parts.iter().enumerate() {
            let Component::Normal(name) = part else {
                return Err("Ruta inválida".into());
            };
            let name = CString::new(name.as_bytes()).map_err(|_| "Ruta inválida")?;
            let final_part = index + 1 == parts.len();
            let flags = if final_part {
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_NOFOLLOW
            } else {
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW
            };
            let mut fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags, 0o600) };
            if fd < 0 && final_part && io::Error::last_os_error().kind() == io::ErrorKind::AlreadyExists {
                return Err("Ya existe un archivo con ese nombre y no se sobrescribe: elige otro nombre".into());
            }
            // Una carpeta intermedia que falta se crea, sin seguir enlaces.
            if fd < 0 && !final_part && io::Error::last_os_error().kind() == io::ErrorKind::NotFound {
                unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o755) };
                fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags, 0o600) };
            }
            if fd < 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            let mut next = unsafe { std::fs::File::from_raw_fd(fd) };
            if final_part {
                return next
                    .write_all(content.as_bytes())
                    .map_err(|e| e.to_string());
            }
            dir = next;
        }
        Err("Falta el nombre".into())
    }
    #[cfg(not(unix))]
    {
        let _ = (workspace, content);
        Err("La creación segura de archivos no está disponible en esta plataforma".into())
    }
}

/// Carpeta personal: `HOME`, o `USERPROFILE` en Windows.
pub fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(Into::into)
}

/// Carpeta donde se guarda lo que se crea si no se pide otra: Descargas, o la carpeta actual.
pub fn default_dir() -> std::path::PathBuf {
    home_dir()
        .map(|home| home.join("Downloads"))
        .filter(|dir| dir.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Destino de un archivo: una ruta relativa va a `base` (Descargas); una absoluta o `~/…` solo
/// se admite dentro de la carpeta personal y fuera de las carpetas ocultas y de Library.
/// Devuelve la carpeta raíz y la ruta bajo ella, para crear sin salirse ni seguir enlaces.
pub fn resolve_save(base: &Path, requested: &str) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    resolve_with(home_dir(), base, requested)
}

fn resolve_with(home: Option<std::path::PathBuf>, base: &Path, requested: &str) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let requested = requested.trim();
    let expanded = match (requested.strip_prefix("~/"), &home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => std::path::PathBuf::from(requested),
    };
    if !expanded.is_absolute() {
        return Ok((base.to_path_buf(), expanded));
    }
    let home = home.ok_or("No se conoce la carpeta personal")?;
    let relative = expanded
        .strip_prefix(&home)
        .map_err(|_| "Solo se puede guardar dentro de tu carpeta personal; para Descargas usa una ruta relativa".to_owned())?;
    let mut parts = relative.components();
    let protected = parts.clone().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')))
        || matches!(parts.next(), Some(Component::Normal(n)) if n == "Library");
    if protected {
        return Err("Esa carpeta está protegida".into());
    }
    Ok((home, relative.to_path_buf()))
}

fn workspace_item(workspace: &Path, relative: &Path) -> Result<std::path::PathBuf, String> {
    let (workspace, relative) = resolve_save(workspace, &relative.to_string_lossy())?;
    let (workspace, relative) = (workspace.as_path(), relative.as_path());
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Usa una ruta relativa dentro del espacio de trabajo".into());
    }
    let root = workspace.canonicalize().map_err(|e| e.to_string())?;
    let item = root
        .join(relative)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !item.starts_with(&root) {
        return Err("La ruta sale del espacio de trabajo".into());
    }
    Ok(item)
}

/// Carpeta de la Papelera: `~/.Trash` en macOS y la de XDG en Linux; Windows no tiene una carpeta equivalente.
fn trash_dir() -> Option<std::path::PathBuf> {
    if cfg!(target_os = "macos") {
        home_dir().map(|h| h.join(".Trash"))
    } else if cfg!(unix) {
        let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute());
        data.or_else(|| home_dir().map(|h| h.join(".local/share"))).map(|d| d.join("Trash/files"))
    } else {
        None
    }
}

/// Mueve un archivo a la Papelera. Mismas rutas permitidas que al crear; solo archivos
/// normales (ni carpetas ni enlaces), y nunca se borra de forma definitiva.
pub fn trash_file(workspace: &Path, requested: &str) -> Result<String, String> {
    let (root, relative) = resolve_save(workspace, requested)?;
    let trash = trash_dir().ok_or("No se conoce la Papelera")?;
    move_to_trash(&root, &relative, &trash).map(|moved| format!("Movido a la Papelera: {moved}"))
}

fn move_to_trash(root: &Path, relative: &Path, trash: &Path) -> Result<String, String> {
    if relative.as_os_str().is_empty() || relative.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err("Usa una ruta relativa dentro de la carpeta de Descargas o una absoluta dentro de tu carpeta personal".into());
    }
    // Se comprueba cada tramo sin seguir enlaces: así no se puede salir de la carpeta.
    let mut target = root.to_path_buf();
    for part in relative.components() {
        target.push(part);
        if std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("No se mueven enlaces simbólicos".into());
        }
    }
    let meta = std::fs::symlink_metadata(&target).map_err(|_| "No existe ese archivo".to_owned())?;
    if !meta.is_file() {
        return Err("Solo se mueven archivos, no carpetas".into());
    }
    std::fs::create_dir_all(trash).map_err(|e| e.to_string())?;
    let name = target.file_name().ok_or("Nombre no válido")?.to_string_lossy().into_owned();
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_owned(), format!(".{extension}")),
        _ => (name.clone(), String::new()),
    };
    // Si ya hay uno con ese nombre en la Papelera, se numera como hace Finder.
    let destination = (1..1000)
        .map(|n| if n == 1 { trash.join(&name) } else { trash.join(format!("{stem} {n}{extension}")) })
        .find(|candidate| std::fs::symlink_metadata(candidate).is_err())
        .ok_or("La Papelera tiene demasiados archivos con ese nombre")?;
    std::fs::rename(&target, &destination).map_err(|e| format!("No se pudo mover a la Papelera: {e}"))?;
    Ok(target.display().to_string())
}

/// Muestra un elemento existente del espacio de trabajo en Finder.
pub fn reveal_workspace_item(workspace: &Path, relative: &Path) -> Result<(), String> {
    let item = workspace_item(workspace, relative)?;
    reveal_resolved(&item)
}

fn reveal_resolved(item: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("/usr/bin/open")
            .arg("-R")
            .arg(item)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("No se pudo mostrar el elemento".into())
        }
    }
    #[cfg(target_os = "windows")]
    {
        // `explorer` devuelve 1 aunque abra la carpeta: no se mira su estado.
        Command::new("explorer").arg(format!("/select,{}", item.display())).status().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        // `xdg-open` no sabe seleccionar: abre la carpeta que lo contiene.
        let status = Command::new("xdg-open").arg(item.parent().unwrap_or(item)).status().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err("No se pudo mostrar el elemento".into()) }
    }
}

/// Abre únicamente aplicaciones predefinidas, sin aceptar rutas ni órdenes.
pub fn open_application(name: &str) -> Result<(), String> {
    let path = match name {
        "Finder" => "/System/Library/CoreServices/Finder.app",
        "Calculator" => "/System/Applications/Calculator.app",
        "TextEdit" => "/System/Applications/TextEdit.app",
        _ => return Err("Aplicación no permitida".into()),
    };
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("/usr/bin/open")
            .arg("-a")
            .arg(path)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("No se pudo abrir la aplicación".into())
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err("Esta acción solo está disponible en macOS".into())
    }
}

fn terminal_safe(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect()
}

/// Abre una dirección HTTPS en el navegador, sin pasar por una shell.
pub fn open_browser(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("Solo se admiten direcciones HTTPS sin credenciales".into());
    }
    #[cfg(target_os = "macos")]
    let program = "/usr/bin/open";
    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let program = "xdg-open";
    let status = Command::new(program)
        .arg(parsed.as_str())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("No se pudo abrir el navegador".into())
    }
}

fn line(prompt: &str) -> io::Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut s = String::new();
    if io::stdin().lock().read_line(&mut s)? == 0 {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(s.trim_end_matches(['\r', '\n']).to_owned())
}
fn notify_terminal() {
    if std::env::var_os("INEXOTTY_LOCAL_BELL").is_some() {
        print!("\x07");
        let _ = io::stdout().flush();
    }
}

/// Consulta cada dos segundos cuánta memoria tiene Ollama cargada y la deja en el medidor.
struct RamPoller {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl RamPoller {
    fn start(meter: std::sync::Arc<view::Meter>) -> Self {
        use std::sync::atomic::Ordering;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let mut waited = 2_000u32;
            while !flag.load(Ordering::Relaxed) {
                if waited >= 2_000 {
                    waited = 0;
                    if let Ok(models) = Chat::running_models() {
                        meter.ram.store(models.iter().fold(0u64, |sum, m| sum.saturating_add(m.size)), Ordering::Relaxed);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
                waited += 100;
            }
        });
        Self { stop, handle: Some(handle) }
    }
}

impl Drop for RamPoller {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Pide un código nuevo antes de una acción. `action` puede tener varias líneas.
fn consent(action: &str) -> bool {
    use view::{AMBER, BOLD, RESET};
    // Un código impredecible impide aceptar una acción con texto pegado antes de verla.
    let mut random = [0u8; 8];
    let Ok(mut source) = std::fs::File::open("/dev/urandom") else {
        return false;
    };
    if source.read_exact(&mut random).is_err() {
        return false;
    }
    let code: String = random.iter().map(|b| format!("{b:02x}")).collect();
    notify_terminal();
    println!("    {AMBER}╭ Permiso necesario{RESET}");
    for text in terminal_safe(action).lines() {
        println!("    {AMBER}│{RESET} {text}");
    }
    line(&format!(
        "    {AMBER}╰{RESET} Escribe {BOLD}{code}{RESET} para permitir, o pulsa Intro para negar: "
    ))
    .is_ok_and(|s| s == code)
}

/// Actualiza los contadores sin que el lector observe JSON parcial.
pub fn write_usage(path: &Path, usage: TokenUsage) -> Result<(), String> {
    settings::write_atomic(path, &serde_json::to_vec(&usage).map_err(|e| e.to_string())?)
}

/// «on», «sí»… activan; «off», «no»… apagan; sin argumento se invierte.
fn parse_toggle(argument: &str, current: bool) -> Option<bool> {
    match argument.trim().to_lowercase().as_str() {
        "" => Some(!current),
        "on" | "si" | "sí" | "1" | "activar" => Some(true),
        "off" | "no" | "0" | "desactivar" => Some(false),
        _ => None,
    }
}

/// Lista los modelos y pide un número. Con un solo modelo no pregunta.
fn pick_model(models: &[String]) -> Result<String, String> {
    use view::{ACCENT, BOLD, DIM, RESET};
    if let [only] = models {
        return Ok(only.clone());
    }
    println!("\n  {BOLD}Modelos locales instalados{RESET}");
    for (index, name) in models.iter().enumerate() {
        println!("  {ACCENT}{}){RESET} {}", index + 1, terminal_safe(name));
    }
    loop {
        let input = line(&format!("  {DIM}Elige un modelo (número):{RESET} ")).map_err(|e| e.to_string())?;
        match input.trim().parse::<usize>() {
            Ok(n) if (1..=models.len()).contains(&n) => return Ok(models[n - 1].clone()),
            _ => println!("  Escribe un número entre 1 y {}.", models.len()),
        }
    }
}

fn save_settings(path: &Path, settings: &Settings) {
    if let Err(error) = write_settings(path, settings) {
        eprintln!("  {}✗{} No se pudieron guardar los ajustes: {error}", view::RED, view::RESET);
    }
}

/// Modelo y estado de los tres ajustes, con el número de herramientas de plugins.
fn show_status(settings: &Settings, chat: &Chat) {
    use view::{BOLD, DIM, RESET, switch};
    let model = if settings.model.is_empty() { "sin elegir" } else { &settings.model };
    let plugins = chat.plugin_tools().len();
    let plugins_label = if settings.plugins && plugins > 0 { format!("plugins · {plugins} herramientas") } else { "plugins".to_owned() };
    println!("  {DIM}modelo{RESET} {BOLD}{}{RESET}", terminal_safe(model));
    println!("  {}   {}   {}", switch("internet", settings.web), switch("equipo", settings.equipment), switch("plugins", settings.plugins).replace("plugins", &plugins_label));
    println!("  {}", switch(if settings.auto_approve { "acciones aprobadas automáticamente" } else { "cada acción pide permiso" }, settings.auto_approve));
}

fn show_notes(notes: impl IntoIterator<Item = String>) {
    for note in notes {
        println!("  {}{}{}", view::DIM, terminal_safe(&note), view::RESET);
    }
}

/// Aplica ajustes mostrando una rueda de espera si hay que arrancar servidores MCP.
fn apply_settings(chat: &mut Chat, settings: Settings, quiet_without_servers: bool) -> Vec<String> {
    let starting = settings.plugins && chat.servers.is_none() && mcp::load_config().is_ok_and(|c| !c.is_empty());
    let spinner = starting.then(|| view::Spinner::start("Arrancando los plugins MCP"));
    let notes = chat.apply(settings);
    drop(spinner);
    // Sin servidores configurados, el arranque no avisa: no hay nada que activar.
    notes.into_iter().filter(|n| !(quiet_without_servers && n == NO_SERVERS)).collect()
}

/// Texto del permiso: qué hace la acción y, si procede, dónde.
fn consent_text(workspace: &Path, name: &str, args: &Value) -> String {
    let (label, detail) = view::describe(name, args);
    let mut text = if detail.is_empty() { label } else { format!("{label}: {detail}") };
    match name {
        "create_file" => {
            if let Some(path) = args["path"].as_str() {
                let shown = resolve_save(workspace, path).map_or_else(|e| e, |(root, rel)| root.join(rel).display().to_string());
                text.push_str(&format!("\ndestino: {shown}"));
            }
        }
        "reveal_workspace_item" => {
            let target = args["path"].as_str().and_then(|p| workspace_item(workspace, Path::new(p)).ok());
            text.push_str(&format!("\ndestino: {}", target.map_or_else(|| "ruta no válida".to_owned(), |p| p.display().to_string())));
        }
        _ => {
            if let Some(server) = args["server"].as_str() {
                text.push_str(&format!("\nservidor: {server} · herramienta {name}"));
            }
        }
    }
    text
}

/// Interfaz de terminal. Solo usa modelos ya instalados; cada acción pide permiso.
/// Sin `model`, se usa el último elegido en esta terminal o se pregunta si hay varios.
pub fn run_interactive(model: Option<&str>, counter_path: &Path) -> Result<(), String> {
    use view::{ACCENT, AMBER, BOLD, DIM, GREEN, RED, RESET};
    let mut models = Chat::models()?;
    if models.is_empty() {
        return Err(
            "No hay modelos locales en Ollama. Instala uno antes de iniciar el chat".into(),
        );
    }
    let settings_file = settings_path(counter_path);
    let saved = read_settings(&settings_file).unwrap_or_default();
    let chosen = match model.filter(|m| !m.is_empty()) {
        Some(requested) if models.iter().any(|name| name == requested) => requested.to_owned(),
        Some(_) => return Err("El modelo no está instalado".into()),
        None if models.contains(&saved.model) => saved.model.clone(),
        None => pick_model(&models)?,
    };
    let mut chat = Chat::new(chosen.clone());
    let mut current = Settings { model: chosen, ..saved };
    println!();
    println!("  {ACCENT}●{RESET} {BOLD}Ollama{RESET}  {DIM}chat local{RESET}");
    show_notes(apply_settings(&mut chat, current.clone(), true));
    current = chat.settings().clone();
    save_settings(&settings_file, &current);
    write_usage(counter_path, chat.usage)?;
    show_status(&current, &chat);
    println!("  {DIM}/ajustes  /modelo  /internet  /equipo  /plugins  /permisos  /salir{RESET}");
    println!("  {DIM}/nuevo  /tokens  /descargar  /web URL  /abrir URL  /crear RUTA{RESET}\n");
    // Conversación completa en Markdown, para que la app pueda extraer el contexto.
    let transcript_file = counter_path.with_extension("transcript.md");
    let mut transcript = String::from("# Conversación con un modelo local de Ollama\n");
    let _ = settings::write_atomic(&transcript_file, transcript.as_bytes());
    let prompt = format!("{ACCENT}{BOLD}Tú ❯{RESET} ");
    loop {
        let input = match line(&prompt) {
            Ok(input) => input,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error.to_string()),
        };
        // Ajustes cambiados desde la barra lateral mientras se esperaba el mensaje.
        if let Some(mut outside) = read_settings(&settings_file)
            && outside != current
        {
            if !models.contains(&outside.model) {
                outside.model = current.model.clone();
            }
            show_notes(apply_settings(&mut chat, outside, false));
            current = chat.settings().clone();
            save_settings(&settings_file, &current);
            println!("  {DIM}Ajustes actualizados desde la barra{RESET}");
            show_status(&current, &chat);
        }
        let (command, argument) = input.split_once(' ').unwrap_or((input.as_str(), ""));
        if command == "/salir" {
            break;
        }
        if command == "/tokens" {
            println!(
                "  {DIM}Tokens procesados:{RESET} {} {DIM}· generados:{RESET} {}",
                chat.usage.prompt, chat.usage.generated
            );
            continue;
        }
        if command == "/ajustes" {
            show_status(&current, &chat);
            let tools = chat.plugin_tools();
            if !tools.is_empty() {
                println!("  {DIM}Herramientas de plugins:{RESET} {}", terminal_safe(&tools.join(", ")));
            }
            continue;
        }
        if command == "/modelo" {
            if let Ok(fresh) = Chat::models()
                && !fresh.is_empty()
            {
                models = fresh;
            }
            let chosen = if models.len() == 1 {
                println!("  Solo hay un modelo instalado: {}", terminal_safe(&models[0]));
                models[0].clone()
            } else {
                pick_model(&models)?
            };
            current.model = chosen;
            chat.apply(current.clone());
            current = chat.settings().clone();
            save_settings(&settings_file, &current);
            show_status(&current, &chat);
            continue;
        }
        if matches!(command, "/internet" | "/equipo" | "/plugins" | "/permisos") {
            let field = match command {
                "/internet" => &mut current.web,
                "/equipo" => &mut current.equipment,
                "/permisos" => &mut current.auto_approve,
                _ => &mut current.plugins,
            };
            // `/permisos preguntar` equivale a apagar la aprobación automática.
            let argument = match argument.trim() {
                "auto" | "automático" | "automatico" => "on",
                "preguntar" | "manual" => "off",
                other => other,
            };
            match parse_toggle(argument, *field) {
                Some(on) => *field = on,
                None => {
                    println!("  Usa {command} on, {command} off o solo {command} para invertirlo.");
                    continue;
                }
            }
            show_notes(apply_settings(&mut chat, current.clone(), false));
            current = chat.settings().clone();
            save_settings(&settings_file, &current);
            show_status(&current, &chat);
            continue;
        }
        if input.trim() == "/nuevo" {
            chat.reset();
            transcript.push_str("\n---\n\n_Conversación nueva_\n");
            let _ = settings::write_atomic(&transcript_file, transcript.as_bytes());
            println!("  {GREEN}✓{RESET} Conversación nueva: el modelo ya no recuerda la anterior.");
            continue;
        }
        if input == "/descargar" {
            match chat.unload() {
                Ok(()) => println!("  {GREEN}✓{RESET} Ollama ha recibido la petición de liberar el modelo."),
                Err(e) => eprintln!("  {RED}✗{RESET} {}", terminal_safe(&e)),
            }
            continue;
        }
        if command == "/web" && !argument.is_empty() {
            let url = argument;
            if !current.web {
                println!("  Internet está desactivado en esta terminal. Usa /internet on.");
            } else if consent(&format!(
                "Leer una página: {}",
                url::Url::parse(url)
                    .map(|u| u.to_string())
                    .unwrap_or_else(|_| url.to_owned())
            )) {
                match read_web(url) {
                    Ok(text) => println!("{}", terminal_safe(&text)),
                    Err(e) => eprintln!("  {RED}✗{RESET} {}", terminal_safe(&e)),
                }
            }
            continue;
        }
        if command == "/abrir" && !argument.is_empty() {
            let url = argument;
            let shown = url::Url::parse(url)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| url.to_owned());
            if !current.web {
                println!("  Internet está desactivado en esta terminal. Usa /internet on.");
            } else if consent(&format!("Abrir en el navegador: {shown}"))
                && let Err(error) = open_browser(url)
            {
                eprintln!("  {RED}✗{RESET} {}", terminal_safe(&error));
            }
            continue;
        }
        if command == "/crear" && !argument.is_empty() {
            let path = argument;
            if !current.equipment {
                println!("  La manipulación del equipo está desactivada en esta terminal. Usa /equipo on.");
                continue;
            }
            let content = line("  Contenido (una línea): ").map_err(|e| e.to_string())?;
            let target = resolve_save(&default_dir(), path);
            let shown = target.as_ref().map_or_else(|e| e.clone(), |(root, rel)| root.join(rel).display().to_string());
            if current.auto_approve || consent(&format!("Crear un archivo: {shown}")) {
                match target.and_then(|(root, rel)| create_file(&root, &rel, &content).map(|()| root.join(rel))) {
                    Ok(full) => println!("  {GREEN}✓{RESET} Archivo creado en {}", terminal_safe(&full.display().to_string())),
                    Err(e) => eprintln!("  {RED}✗{RESET} {}", terminal_safe(&e)),
                }
            }
            continue;
        }
        if input.trim().is_empty() {
            continue;
        }
        let workspace = default_dir();
        let auto = current.auto_approve;
        let started = std::time::Instant::now();
        let before = chat.usage;
        let meter = std::sync::Arc::new(view::Meter::default());
        let ram = RamPoller::start(std::sync::Arc::clone(&meter));
        let mut live_written = std::time::Instant::now();
        // La velocidad se mide solo mientras el modelo escribe, sin la lectura del prompt.
        let mut gen_started: Option<std::time::Instant> = None;
        let mut gen_time = std::time::Duration::ZERO;
        let mut spinner: Option<view::Spinner> = None;
        let mut tools_used = 0usize;
        let mut tool_notes: Vec<String> = Vec::new();
        let mut stepped = false;
        println!();
        let result = chat.send_with_steps(
            &input,
            &workspace,
            |name, args| {
                if auto {
                    // Aprobada sin pedir nada: se ve igualmente qué se hace y dónde.
                    println!("    {GREEN}✓{RESET} {DIM}Aprobado automáticamente{RESET}");
                    true
                } else {
                    consent(&consent_text(&workspace, name, args))
                }
            },
            |step| {
                // Los tokens en vivo solo actualizan el medidor; el resto de pasos reescribe la línea.
                if let Step::Generating { prompt, generated } = &step {
                    gen_started.get_or_insert_with(std::time::Instant::now);
                    meter.generated.store(generated.saturating_sub(before.generated), std::sync::atomic::Ordering::Relaxed);
                    // El panel de consumo de la app lee este archivo: se renueva unas veces por segundo.
                    if live_written.elapsed() >= std::time::Duration::from_millis(400) {
                        live_written = std::time::Instant::now();
                        let _ = write_usage(counter_path, TokenUsage { prompt: *prompt, generated: *generated });
                    }
                    return;
                }
                // Cada paso para y borra la rueda anterior antes de escribir.
                spinner = None;
                match step {
                    Step::Generating { .. } => {}
                    Step::Thinking { round } => {
                        meter.generated.store(0, std::sync::atomic::Ordering::Relaxed);
                        spinner = Some(view::Spinner::start_meter(if round == 1 { "Pensando" } else { "Analizando el resultado" }, std::sync::Arc::clone(&meter)));
                    }
                    Step::Replied { .. } => {
                        if let Some(at) = gen_started.take() {
                            gen_time += at.elapsed();
                        }
                    }
                    Step::Tool { name, args } => {
                        stepped = true;
                        let (label, detail) = view::describe(&name, &args);
                        tool_notes.push(format!("\n### Herramienta: {label}{}\n", if detail.is_empty() { String::new() } else { format!(" · {detail}") }));
                        println!("  {AMBER}▸{RESET} {BOLD}{label}{RESET}  {DIM}{detail}{RESET}");
                    }
                    Step::Denied => {
                        tool_notes.push("Denegada por el usuario.\n".to_owned());
                        println!("    {RED}✗{RESET} Denegado");
                    }
                    Step::Running => spinner = Some(view::Spinner::start("Ejecutando")),
                    Step::Finished { ok, summary, output, millis } => {
                        tools_used += 1;
                        tool_notes.push(format!("Resultado ({}):\n\n````text\n{}\n````\n", if ok { "correcto" } else { "con error" }, output.trim_end()));
                        let (mark, color) = if ok { ("✓", GREEN) } else { ("✗", RED) };
                        let time = view::seconds(std::time::Duration::from_millis(millis as u64));
                        println!("    {color}{mark}{RESET} {}  {DIM}· {time}{RESET}", terminal_safe(&summary));
                    }
                }
            },
        );
        drop(spinner);
        drop(ram);
        if let Err(e) = write_usage(counter_path, chat.usage) {
            eprintln!("  {RED}✗{RESET} No se pudieron guardar los tokens: {e}");
        }
        transcript.push_str(&format!("\n## Tú\n\n{}\n", input.trim_end()));
        for note in &tool_notes {
            transcript.push_str(note);
        }
        match &result {
            Ok(answer) => transcript.push_str(&format!("\n## {}\n\n{}\n", current.model, answer.trim_end())),
            Err(e) => transcript.push_str(&format!("\n## Error\n\n{e}\n")),
        }
        let _ = settings::write_atomic(&transcript_file, transcript.as_bytes());
        match result {
            Ok(answer) => {
                // Con pasos mostrados, una línea en blanco los separa de la respuesta.
                if stepped {
                    println!();
                }
                println!("  {ACCENT}●{RESET} {BOLD}{}{RESET}", terminal_safe(&current.model));
                let width = view::terminal_width().saturating_sub(4);
                let lines = view::render_markdown(&answer, width);
                if lines.is_empty() {
                    println!("    {DIM}(sin respuesta){RESET}");
                }
                for text in lines {
                    println!("{}", if text.is_empty() { String::new() } else { format!("    {text}") });
                }
                let (input_tokens, output_tokens) = (chat.usage.prompt - before.prompt, chat.usage.generated - before.generated);
                let tools = match tools_used {
                    0 => String::new(),
                    1 => " · 1 herramienta".to_owned(),
                    n => format!(" · {n} herramientas"),
                };
                let speed = if output_tokens > 0 && gen_time.as_secs_f64() >= 0.05 {
                    format!(" · {:.1} tok/s", output_tokens as f64 / gen_time.as_secs_f64()).replace('.', ",")
                } else {
                    String::new()
                };
                let memory = match meter.ram.load(std::sync::atomic::Ordering::Relaxed) {
                    0 => String::new(),
                    bytes => format!(" · RAM {}", view::size(bytes)),
                };
                let context = chat.context_note();
                println!(
                    "\n  {DIM}↳ {} · {input_tokens} entrada · {output_tokens} salida{speed}{memory}{tools}{context}{RESET}\n",
                    view::seconds(started.elapsed())
                );
            }
            Err(e) => eprintln!("\n  {RED}✗{RESET} {}\n", terminal_safe(&e)),
        }
        notify_terminal();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "usa la red"]
    fn lee_canal_de_youtube() {
        let text = super::read_web("https://www.youtube.com/@rickyedit/videos").unwrap();
        println!("{text}");
        assert!(text.contains("youtube.com/watch?v="), "{text}");
    }

    #[test]
    fn feed_de_youtube() {
        let xml = "<feed><entry><id>x</id><yt:videoId>abc123</yt:videoId><title>Uno &amp; dos</title><published>2026-12-05T10:00:00+00:00</published></entry><entry><yt:videoId>def456</yt:videoId><title>Tres</title><published>2026-12-01T10:00:00+00:00</published></entry></feed>";
        let v = super::parse_youtube_feed(xml, 5);
        assert_eq!(v[0], "1. Uno & dos (2026-12-05) https://www.youtube.com/watch?v=abc123");
        assert_eq!(v.len(), 2);
        assert_eq!(super::parse_youtube_feed(xml, 1).len(), 1);
        let html = "x \"channelId\":\"UCabcdefghijklmnopqrstuv\" y";
        assert_eq!(super::youtube_channel_id(html).as_deref(), Some("UCabcdefghijklmnopqrstuv"));
        assert_eq!(super::youtube_channel_id("sin canal"), None);
    }

    use super::*;
    #[test]
    #[ignore = "requiere Ollama y un modelo local"]
    fn modelo_propone_herramienta_y_respeta_denegacion() {
        let mut chat = Chat::new("qwen3:4b-agente");
        let mut calls = 0;
        let result = chat.send_with_consent(
            "Abre https://example.com en el navegador usando la herramienta disponible.",
            Path::new("."),
            |_, _| {
                calls += 1;
                false
            },
        );
        let unload = chat.unload();
        assert!(result.is_ok(), "{result:?}");
        assert!(calls > 0, "el modelo no propuso ninguna herramienta");
        assert!(unload.is_ok(), "{unload:?}");
        assert!(chat.usage.generated > 0);
    }
    #[test]
    fn empezar_de_cero_olvida_la_conversacion_y_conserva_el_consumo() {
        let mut chat = Chat::new("modelo");
        chat.messages.push(json!({"role":"user","content":"hola"}));
        chat.context = Some((10, 100));
        chat.usage.prompt = 7;
        chat.reset();
        assert!(chat.messages.is_empty() && chat.context_note().is_empty());
        assert_eq!(chat.usage.prompt, 7);
    }
    #[test]
    fn los_resultados_antiguos_se_resumen_una_sola_vez() {
        let long = "á".repeat(5_000);
        let mut messages = vec![json!({"role":"user","content":long.clone()}), json!({"role":"tool","content":long.clone()}), json!({"role":"tool","content":"corto"})];
        shorten_old_results(&mut messages);
        let once = messages[1]["content"].as_str().unwrap().to_owned();
        assert!(once.chars().count() < 700 && once.ends_with("lo necesitas]"));
        assert_eq!(messages[0]["content"], long.as_str(), "lo que escribió el usuario no se toca");
        assert_eq!(messages[2]["content"], "corto");
        shorten_old_results(&mut messages);
        assert_eq!(messages[1]["content"], once.as_str());
    }
    #[test]
    fn solo_se_vetan_las_direcciones_reservadas() {
        let public = |ip: &str| public_ip(ip.parse().unwrap());
        for ip in ["192.0.43.8", "192.0.66.2", "104.18.24.232"] {
            assert!(public(ip), "{ip}");
        }
        for ip in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "169.254.1.1", "100.64.0.1", "192.0.0.8", "192.0.2.1", "198.51.100.7", "203.0.113.9", "198.18.0.1", "224.0.0.1", "0.0.0.0", "::1"] {
            assert!(!public(ip), "{ip}");
        }
    }
    #[test]
    fn una_redireccion_se_cuenta_en_vez_de_devolver_vacio() {
        assert_eq!(readable_response("hola\n"), Ok("hola".into()));
        assert_eq!(readable_response("uno\ndos\n"), Ok("uno\ndos".into()));
        let error = readable_response("<html>301</html>\nhttps://www.iana.org/").unwrap_err();
        assert!(error.contains("https://www.iana.org/"), "{error}");
    }
    #[test]
    fn una_pagina_llega_al_modelo_como_texto() {
        let html = "<!DOCTYPE html><html><head><STYLE>p{color:red}</STYLE><script>var a='<p>no</p>';</script></head>\
                    <body><!-- nota --><h1>Título</h1><p>Hola &amp; adiós</p><script>x()";
        assert_eq!(page_text(html), "Título Hola & adiós");
        assert_eq!(page_text("{\"a\": \"<b>\"}"), "{\"a\": \"<b>\"}", "lo que no es HTML no se toca");
        assert_eq!(tool_result_limit(8_192), 12_288);
    }
    #[test]
    fn avisa_cuando_el_contexto_casi_se_llena() {
        assert_eq!(context_note(2_048, 8_192), " · contexto 25 %");
        assert!(context_note(7_200, 8_192).contains("casi lleno"));
        assert_eq!(context_note(9_000, 8_192), " · contexto 100 % (casi lleno: se olvidará el principio)");
        assert_eq!(context_note(1, 0), "");
    }
    #[test]
    fn el_contexto_pedido_no_pasa_del_maximo_del_modelo() {
        let info = |max: u64| json!({"model_info": {"general.architecture": "qwen3", "qwen3.context_length": max}});
        assert_eq!(context_window(&info(262_144)), 8_192);
        assert_eq!(context_window(&info(2_048)), 2_048);
        assert_eq!(context_window(&info(0)), 8_192);
        assert_eq!(context_window(&json!({})), 8_192);
    }
    #[test]
    fn solo_se_admiten_direcciones_de_este_equipo() {
        for ok in ["http://127.0.0.1:11435", "http://127.0.0.1:11434/", "http://localhost:9999"] {
            assert!(is_local_base(ok), "{ok}");
        }
        for bad in ["http://192.168.1.5:11434", "https://127.0.0.1", "http://ejemplo.com", "http://127.0.0.1:1/ruta", "http://u:p@127.0.0.1", "http://[::1]:1", "x"] {
            assert!(!is_local_base(bad), "{bad}");
        }
    }

    #[test]
    fn los_archivos_van_a_descargas_salvo_que_se_pida_otra_ubicacion() {
        let home = Some(std::path::PathBuf::from("/Users/ana"));
        let base = Path::new("/Users/ana/Downloads");
        let resolve = |p: &str| resolve_with(home.clone(), base, p);
        assert_eq!(resolve("pagina.html").unwrap(), (base.to_path_buf(), "pagina.html".into()));
        assert_eq!(resolve("juegos/a.html").unwrap().1, Path::new("juegos/a.html"));
        assert_eq!(resolve("/Users/ana/Documents/nota.txt").unwrap(), ("/Users/ana".into(), "Documents/nota.txt".into()));
        assert_eq!(resolve("~/Escritorio/x.md").unwrap(), ("/Users/ana".into(), "Escritorio/x.md".into()));
        for bad in ["/etc/passwd", "/Downloads/a.html", "/Users/ana/.ssh/id", "~/.zshrc", "/Users/ana/Library/x", "/Users/ana/Documents/.oculto/a"] {
            assert!(resolve(bad).is_err(), "{bad}");
        }
        // Una ruta relativa que sale de la carpeta la rechaza `create_file`, no el resolvedor.
        let root = std::env::temp_dir().join(format!("inexotty-guardar-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(create_file(&root, Path::new("../fuera.txt"), "x").is_err());
        // Las carpetas que faltan se crean, sin seguir enlaces.
        create_file(&root, Path::new("a/b/c.txt"), "hola").unwrap();
        assert_eq!(std::fs::read_to_string(root.join("a/b/c.txt")).unwrap(), "hola");
        assert!(create_file(&root, Path::new("a/b/c.txt"), "otra").is_err(), "no sobrescribe");
        std::fs::remove_dir_all(root).unwrap();
        assert!(system_prompt(base).contains("/Users/ana/Downloads"));
    }

    #[test]
    fn mover_a_la_papelera_con_limites() {
        let base = std::env::temp_dir().join(format!("inexotty-papelera-{}", std::process::id()));
        let (root, trash) = (base.join("Downloads"), base.join(".Trash"));
        std::fs::create_dir_all(root.join("carpeta")).unwrap();
        std::fs::write(root.join("a.html"), "uno").unwrap();
        assert!(move_to_trash(&root, Path::new("a.html"), &trash).unwrap().ends_with("a.html"));
        assert!(!root.join("a.html").exists());
        assert_eq!(std::fs::read_to_string(trash.join("a.html")).unwrap(), "uno");
        // Otro con el mismo nombre se numera, y no se pisa el primero.
        std::fs::write(root.join("a.html"), "dos").unwrap();
        move_to_trash(&root, Path::new("a.html"), &trash).unwrap();
        assert_eq!(std::fs::read_to_string(trash.join("a 2.html")).unwrap(), "dos");
        assert_eq!(std::fs::read_to_string(trash.join("a.html")).unwrap(), "uno");
        // Ni carpetas, ni inexistentes, ni rutas que salen.
        assert!(move_to_trash(&root, Path::new("carpeta"), &trash).unwrap_err().contains("carpetas"));
        assert!(move_to_trash(&root, Path::new("nada.txt"), &trash).is_err());
        assert!(move_to_trash(&root, Path::new("../fuera"), &trash).is_err());
        #[cfg(unix)]
        {
            std::fs::write(base.join("secreto.txt"), "x").unwrap();
            std::os::unix::fs::symlink(base.join("secreto.txt"), root.join("enlace.txt")).unwrap();
            assert!(move_to_trash(&root, Path::new("enlace.txt"), &trash).unwrap_err().contains("enlaces"));
            std::os::unix::fs::symlink(&base, root.join("salida")).unwrap();
            assert!(move_to_trash(&root, Path::new("salida/secreto.txt"), &trash).is_err(), "no sigue enlaces a otras carpetas");
            assert!(base.join("secreto.txt").exists());
        }
        // Crear sobre un nombre existente da un motivo claro.
        std::fs::write(root.join("b.html"), "x").unwrap();
        assert!(create_file(&root, Path::new("b.html"), "y").unwrap_err().contains("elige otro nombre"));
        std::fs::remove_dir_all(base).unwrap();
        let prompt = system_prompt(Path::new("/d"));
        assert!(prompt.contains("trash_file") && prompt.contains("busca en internet") && prompt.contains("solo lo que una herramienta confirme"));
    }

    #[test]
    fn controla_aplicaciones_y_escapes() {
        assert!(open_application("/bin/sh").is_err());
        assert_eq!(terminal_safe("a\x1b[31mb"), "a[31mb");
    }
    #[test]
    #[ignore = "requiere Ollama y un modelo local"]
    fn modelo_crea_archivo_aprobado() {
        let root = std::env::temp_dir().join(format!("inexotty-modelo-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut chat = Chat::new("qwen3:4b-agente");
        let mut approved = 0;
        let result = chat.send_with_consent(
            "Usa create_file para crear exactamente nota.txt con el contenido hola.",
            &root,
            |name, _| {
                if name == "create_file" {
                    approved += 1;
                    true
                } else {
                    false
                }
            },
        );
        let content = std::fs::read_to_string(root.join("nota.txt"));
        let unload = chat.unload();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(result.is_ok(), "{result:?}");
        assert!(approved > 0);
        assert_eq!(content.unwrap(), "hola");
        assert!(unload.is_ok());
    }
    #[test]
    #[ignore = "requiere conexión HTTPS pública"]
    fn lee_web_publica() {
        let moved = read_web("https://iana.org/").unwrap_err();
        assert!(moved.contains("https://www.iana.org/"), "{moved}");
        let page = read_web("https://www.iana.org/").unwrap();
        assert!(page.contains("Internet Assigned Numbers Authority"));
    }

    #[test]
    fn los_ajustes_deciden_que_herramientas_ve_el_modelo() {
        let names = |settings: &Settings| -> Vec<String> {
            tools_schema(settings, None).iter().map(|t| t["function"]["name"].as_str().unwrap().to_owned()).collect()
        };
        let all = names(&Settings::default());
        assert_eq!(all.len(), 7);
        let no_web = names(&Settings { web: false, ..Settings::default() });
        assert_eq!(no_web, ["create_file", "trash_file", "reveal_workspace_item", "open_application"]);
        let no_equipment = names(&Settings { equipment: false, ..Settings::default() });
        assert_eq!(no_equipment, ["search_web", "read_web", "open_browser"]);
        assert!(names(&Settings { web: false, equipment: false, plugins: true, ..Settings::default() }).is_empty());
    }

    #[test]
    fn interruptores_y_resultados_de_busqueda() {
        assert_eq!(parse_toggle("", true), Some(false));
        assert_eq!(parse_toggle("", false), Some(true));
        assert_eq!(parse_toggle(" ON ", false), Some(true));
        assert_eq!(parse_toggle("no", true), Some(false));
        assert_eq!(parse_toggle("quizá", true), None);
        assert_eq!(strip_tags("un <span class=\"x\">dato</span> &amp; &quot;otro&quot;"), "un dato & \"otro\"");
        assert!(search_web("").is_err());
        assert!(search_web("a\nb").is_err());
    }

    #[test]
    fn resultados_de_searxng() {
        let body = r#"{"answers":["21 °C"],"results":[{"title":"El <b>tiempo</b>","url":"https://example.com/t","content":"Hoy &amp; mañana","publishedDate":"2026-12-05T10:00:00"},{"title":"Sin enlace"}]}"#;
        let found = parse_searxng(body).unwrap();
        assert!(found.contains("- Respuesta: 21 °C"), "{found}");
        assert!(found.contains("- El tiempo [2026-12-05]: Hoy & mañana (https://example.com/t)"), "{found}");
        assert!(!found.contains("Sin enlace"));
        assert_eq!(parse_searxng(r#"{"results":[]}"#), None);
        assert_eq!(parse_searxng("<html>404</html>"), None);
        // Solo servidores locales: una dirección externa no se usa nunca.
        assert!(is_local_base("http://127.0.0.1:8889/"));
        assert!(!is_local_base("http://searx.example.com/"));
        assert!(!is_local_base("https://127.0.0.1:8889/"));
    }

    #[test]
    #[ignore = "requiere SearXNG local en INEXOTTY_SEARXNG"]
    fn busca_en_searxng() {
        let found = search_web("temperatura actual en Valencia").unwrap();
        assert!(found.starts_with("Web (SearXNG)"), "{found}");
        println!("{found}");
    }

    #[test]
    #[ignore = "requiere conexión HTTPS pública"]
    fn busca_en_internet() {
        let found = search_web("Rust lenguaje de programación").unwrap();
        assert!(found.contains("Wikipedia"), "{found}");
        println!("{found}");
    }

    #[test]
    fn redes_privadas_rechazadas() {
        for ip in [
            "127.0.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "10.0.0.1",
            "100.64.0.1",
            "::1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_ip("8.8.8.8".parse().unwrap()));
    }
    #[test]
    fn ruta_relativa_sin_sobrescritura() {
        let root = std::env::temp_dir().join(format!("inexotty-asistente-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(create_file(&root, Path::new("../fuera"), "x").is_err());
        create_file(&root, Path::new("nota"), "hola").unwrap();
        assert!(create_file(&root, Path::new("nota"), "otra").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, root.join("enlace")).unwrap();
            assert!(create_file(&root, Path::new("enlace/escapada"), "x").is_err());
        }
        assert_eq!(std::fs::read_to_string(root.join("nota")).unwrap(), "hola");
        std::fs::remove_dir_all(root).unwrap();
    }
}
