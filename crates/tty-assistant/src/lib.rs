//! Chat local con Ollama y acciones acotadas que requieren permiso individual.

pub mod mcp;
pub mod settings;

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
    String::from_utf8(output.stdout).map_err(|_| "La respuesta no es UTF-8".into())
}

fn api(path: &str, data: Option<&Value>) -> Result<Value, String> {
    let url = format!("{OLLAMA}{path}");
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

pub struct Chat {
    model: String,
    messages: Vec<Value>,
    pub usage: TokenUsage,
    settings: Settings,
    servers: Option<mcp::Servers>,
}

/// Aviso de que no hay servidores MCP configurados; al arrancar el chat se calla.
const NO_SERVERS: &str = "Plugins: no hay servidores MCP en ~/.config/inexotty/mcp.json";

/// Herramientas que dependen de «internet» y de «equipo». Las de plugins vienen de MCP.
const WEB_TOOLS: [&str; 3] = ["read_web", "search_web", "open_browser"];
const EQUIPMENT_TOOLS: [&str; 3] = ["create_file", "reveal_workspace_item", "open_application"];

fn builtin_tools() -> Vec<Value> {
    vec![
        json!({"type":"function", "function":{"name":"search_web", "description":"Busca en Wikipedia y en las respuestas instantáneas de DuckDuckGo con permiso del usuario. Devuelve títulos, resúmenes y enlaces; para leer una página completa usa read_web", "parameters":{"type":"object", "required":["query"], "properties":{"query":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"read_web", "description":"Lee una página HTTPS pública con permiso del usuario", "parameters":{"type":"object", "required":["url"], "properties":{"url":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"create_file", "description":"Crea un archivo nuevo en el directorio de trabajo con permiso del usuario", "parameters":{"type":"object", "required":["path", "content"], "properties":{"path":{"type":"string"}, "content":{"type":"string"}}}}}),
        json!({"type":"function", "function":{"name":"reveal_workspace_item", "description":"Muestra un archivo existente del espacio de trabajo en Finder con permiso del usuario", "parameters":{"type":"object", "required":["path"], "properties":{"path":{"type":"string"}}}}}),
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
        }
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
                    let servers = mcp::Servers::start(configs);
                    notes.push(format!("Plugins: {} herramientas disponibles", servers.tools.len()));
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
        mut approve: F,
    ) -> Result<String, String>
    where
        F: FnMut(&str, &Value) -> bool,
    {
        if !Self::is_local_model(&self.model) {
            return Err("El modelo no está disponible en local".into());
        }
        let mut messages = self.messages.clone();
        messages.push(json!({"role":"user", "content":text}));
        for _ in 0..5 {
            let mut request = json!({"model": format!("{}:local", self.model), "messages": messages, "stream": false});
            let tools = tools_schema(&self.settings, self.servers.as_ref());
            if !tools.is_empty() {
                request["tools"] = Value::Array(tools);
            }
            let response = api("/api/chat", Some(&request))?;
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
                let result = if let Some(index) = plugin {
                    if !approve(name, &display_args) {
                        Err("El usuario no ha autorizado esta acción".to_owned())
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
                } else if !approve(name, &display_args) {
                    Err("El usuario no ha autorizado esta acción".to_owned())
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
                                create_file(workspace, Path::new(path), content)
                                    .map(|_| "Archivo creado".to_owned())
                            }
                            _ => Err("Faltan path o content".to_owned()),
                        },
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
                let content = result.unwrap_or_else(|e| format!("Error: {e}"));
                // Limita el texto externo que se devuelve al contexto del modelo.
                let content: String = content.chars().take(32_000).collect();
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

/// Busca en Wikipedia (en español y, si no hay resultados, en inglés) y en las respuestas
/// instantáneas de DuckDuckGo. Los destinos son fijos y por HTTPS: el modelo solo elige el
/// texto de la consulta. Para una búsqueda web completa se activa un plugin MCP de búsqueda.
pub fn search_web(query: &str) -> Result<String, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 200 || query.chars().any(char::is_control) {
        return Err("Consulta no válida".into());
    }
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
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
    if out.is_empty() {
        Err("Sin resultados. Para una búsqueda web completa activa un plugin MCP de búsqueda.".into())
    } else {
        Ok(out)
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
                && !(o[0] == 192 && o[1] == 0)
                && !(o[0] == 198 && (o[1] == 18 || o[1] == 19))
        }
        // Se evita resolver direcciones locales o mapeadas mediante IPv6.
        IpAddr::V6(_) => false,
    }
}

/// Lee una página HTTPS pública sin redirecciones ni proxy, tras obtener consentimiento.
pub fn read_web(url: &str) -> Result<String, String> {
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
    curl(
        &[
            "--max-time",
            "15",
            "--proto",
            "=https",
            "--ipv4",
            "--resolve",
            &resolve,
            "--",
            parsed.as_str(),
        ],
        None,
    )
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
            let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags, 0o600) };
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

fn workspace_item(workspace: &Path, relative: &Path) -> Result<std::path::PathBuf, String> {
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
    #[cfg(not(target_os = "macos"))]
    {
        let _ = item;
        Err("Esta acción solo está disponible en macOS".into())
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

fn consent(action: &str) -> bool {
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
    line(&format!(
        "¿Permitir {}? Escribe {}: ",
        terminal_safe(action),
        code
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
    if let [only] = models {
        return Ok(only.clone());
    }
    println!("Modelos locales instalados:");
    for (index, name) in models.iter().enumerate() {
        println!("  {}) {}", index + 1, terminal_safe(name));
    }
    loop {
        let input = line("Elige un modelo (número): ").map_err(|e| e.to_string())?;
        match input.trim().parse::<usize>() {
            Ok(n) if (1..=models.len()).contains(&n) => return Ok(models[n - 1].clone()),
            _ => println!("Escribe un número entre 1 y {}.", models.len()),
        }
    }
}

fn save_settings(path: &Path, settings: &Settings) {
    if let Err(error) = write_settings(path, settings) {
        eprintln!("No se pudieron guardar los ajustes: {error}");
    }
}

/// Interfaz de terminal. Solo usa modelos ya instalados; cada acción pide permiso.
/// Sin `model`, se usa el último elegido en esta terminal o se pregunta si hay varios.
pub fn run_interactive(model: Option<&str>, counter_path: &Path) -> Result<(), String> {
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
    if current.plugins && mcp::load_config().is_ok_and(|c| !c.is_empty()) {
        println!("Arrancando los plugins MCP…");
    }
    for note in chat.apply(current.clone()) {
        // Sin servidores configurados, el arranque no avisa: no hay nada que activar.
        if note != NO_SERVERS {
            println!("{}", terminal_safe(&note));
        }
    }
    current = chat.settings().clone();
    save_settings(&settings_file, &current);
    write_usage(counter_path, chat.usage)?;
    println!("{}", terminal_safe(&current.summary()));
    println!(
        "Escribe tu mensaje. /ajustes, /modelo, /internet, /equipo, /plugins, /tokens, /descargar, /web URL, /abrir URL, /crear RUTA, /salir"
    );
    loop {
        let input = match line("Tú: ") {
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
            for note in chat.apply(outside) {
                println!("{}", terminal_safe(&note));
            }
            current = chat.settings().clone();
            save_settings(&settings_file, &current);
            println!("Ajustes actualizados desde la barra: {}", terminal_safe(&current.summary()));
        }
        let (command, argument) = input.split_once(' ').unwrap_or((input.as_str(), ""));
        if command == "/salir" {
            break;
        }
        if command == "/tokens" {
            println!(
                "Tokens procesados: {} · generados: {}",
                chat.usage.prompt, chat.usage.generated
            );
            continue;
        }
        if command == "/ajustes" {
            println!("{}", terminal_safe(&current.summary()));
            let tools = chat.plugin_tools();
            if !tools.is_empty() {
                println!("Herramientas de plugins: {}", terminal_safe(&tools.join(", ")));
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
                println!("Solo hay un modelo instalado: {}", terminal_safe(&models[0]));
                models[0].clone()
            } else {
                pick_model(&models)?
            };
            current.model = chosen;
            chat.apply(current.clone());
            current = chat.settings().clone();
            save_settings(&settings_file, &current);
            println!("{}", terminal_safe(&current.summary()));
            continue;
        }
        if matches!(command, "/internet" | "/equipo" | "/plugins") {
            let field = match command {
                "/internet" => &mut current.web,
                "/equipo" => &mut current.equipment,
                _ => &mut current.plugins,
            };
            match parse_toggle(argument, *field) {
                Some(on) => *field = on,
                None => {
                    println!("Usa {command} on, {command} off o solo {command} para invertirlo.");
                    continue;
                }
            }
            for note in chat.apply(current.clone()) {
                println!("{}", terminal_safe(&note));
            }
            current = chat.settings().clone();
            save_settings(&settings_file, &current);
            println!("{}", terminal_safe(&current.summary()));
            continue;
        }
        if input == "/descargar" {
            match chat.unload() {
                Ok(()) => println!("Ollama ha recibido la petición de liberar el modelo."),
                Err(e) => eprintln!("{}", terminal_safe(&e)),
            }
            continue;
        }
        if command == "/web" && !argument.is_empty() {
            let url = argument;
            if !current.web {
                println!("Internet está desactivado en esta terminal. Usa /internet on.");
            } else if consent(&format!(
                "leer {}",
                url::Url::parse(url)
                    .map(|u| u.to_string())
                    .unwrap_or_else(|_| url.to_owned())
            )) {
                match read_web(url) {
                    Ok(text) => println!("{}", terminal_safe(&text)),
                    Err(e) => eprintln!("{}", terminal_safe(&e)),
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
                println!("Internet está desactivado en esta terminal. Usa /internet on.");
            } else if consent(&format!("abrir {shown} en el navegador"))
                && let Err(error) = open_browser(url)
            {
                eprintln!("{}", terminal_safe(&error));
            }
            continue;
        }
        if command == "/crear" && !argument.is_empty() {
            let path = argument;
            if !current.equipment {
                println!("La manipulación del equipo está desactivada en esta terminal. Usa /equipo on.");
                continue;
            }
            let content = line("Contenido (una línea): ").map_err(|e| e.to_string())?;
            if consent(&format!(
                "crear {}",
                std::env::current_dir()
                    .unwrap_or_default()
                    .join(path)
                    .display()
            )) {
                match std::env::current_dir()
                    .map_err(|e| e.to_string())
                    .and_then(|root| create_file(&root, Path::new(path), &content))
                {
                    Ok(()) => println!("Archivo creado."),
                    Err(e) => eprintln!("{}", terminal_safe(&e)),
                }
            }
            continue;
        }
        if input.trim().is_empty() {
            continue;
        }
        let workspace = std::env::current_dir().map_err(|e| e.to_string())?;
        let result = chat.send_with_consent(&input, &workspace, |name, args| {
            let destination = if name == "create_file" {
                args["path"]
                    .as_str()
                    .map(|p| format!(" con destino {}", workspace.join(p).display()))
                    .unwrap_or_default()
            } else if name == "reveal_workspace_item" {
                args["path"]
                    .as_str()
                    .and_then(|p| workspace_item(&workspace, Path::new(p)).ok())
                    .map(|p| format!(" con destino {}", p.display()))
                    .unwrap_or_else(|| " (ruta no válida)".into())
            } else {
                String::new()
            };
            consent(&format!(
                "la acción {name}{destination} con argumentos {}",
                args
            ))
        });
        if let Err(e) = write_usage(counter_path, chat.usage) {
            eprintln!("No se pudieron guardar los tokens: {e}");
        }
        match result {
            Ok(answer) => println!("\n{}\n", terminal_safe(&answer)),
            Err(e) => eprintln!("{}", terminal_safe(&e)),
        }
        notify_terminal();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
        let page = read_web("https://www.iana.org/").unwrap();
        assert!(page.contains("Internet Assigned Numbers Authority"));
    }

    #[test]
    fn los_ajustes_deciden_que_herramientas_ve_el_modelo() {
        let names = |settings: &Settings| -> Vec<String> {
            tools_schema(settings, None).iter().map(|t| t["function"]["name"].as_str().unwrap().to_owned()).collect()
        };
        let all = names(&Settings::default());
        assert_eq!(all.len(), 6);
        let no_web = names(&Settings { web: false, ..Settings::default() });
        assert_eq!(no_web, ["create_file", "reveal_workspace_item", "open_application"]);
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
