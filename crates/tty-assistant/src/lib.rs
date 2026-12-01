//! Chat local con Ollama y acciones acotadas que requieren permiso individual.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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
}

fn tools_schema() -> Value {
    json!([
        {"type":"function", "function":{"name":"read_web", "description":"Lee una página HTTPS pública con permiso del usuario", "parameters":{"type":"object", "required":["url"], "properties":{"url":{"type":"string"}}}}},
        {"type":"function", "function":{"name":"create_file", "description":"Crea un archivo nuevo en el directorio de trabajo con permiso del usuario", "parameters":{"type":"object", "required":["path", "content"], "properties":{"path":{"type":"string"}, "content":{"type":"string"}}}}},
        {"type":"function", "function":{"name":"reveal_workspace_item", "description":"Muestra un archivo existente del espacio de trabajo en Finder con permiso del usuario", "parameters":{"type":"object", "required":["path"], "properties":{"path":{"type":"string"}}}}},
        {"type":"function", "function":{"name":"open_application", "description":"Abre Finder, Calculator o TextEdit en macOS con permiso del usuario", "parameters":{"type":"object", "required":["name"], "properties":{"name":{"type":"string", "enum":["Finder", "Calculator", "TextEdit"]}}}}},
        {"type":"function", "function":{"name":"open_browser", "description":"Abre una URL HTTPS en el navegador con permiso del usuario", "parameters":{"type":"object", "required":["url"], "properties":{"url":{"type":"string"}}}}}
    ])
}

impl Chat {
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            messages: Vec::new(),
            usage: TokenUsage::default(),
        }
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
            let response = api(
                "/api/chat",
                Some(
                    &json!({"model": format!("{}:local", self.model), "messages": messages, "stream": false, "tools": tools_schema()}),
                ),
            )?;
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
                let result = if !matches!(
                    name,
                    "read_web"
                        | "create_file"
                        | "open_browser"
                        | "open_application"
                        | "reveal_workspace_item"
                ) {
                    Err("Herramienta desconocida".to_owned())
                } else if !approve(name, &display_args) {
                    Err("El usuario no ha autorizado esta acción".to_owned())
                } else {
                    match name {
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
    use std::fs::OpenOptions;
    let name = path
        .file_name()
        .ok_or("Falta el nombre del contador")?
        .to_string_lossy();
    let bytes = serde_json::to_vec(&usage).map_err(|e| e.to_string())?;
    for _ in 0..100 {
        let mut random = [0u8; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut random))
            .map_err(|e| e.to_string())?;
        let nonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let temporary = path.with_file_name(format!(".{name}.{nonce}.tmp"));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        let result = file
            .write_all(&bytes)
            .and_then(|_| std::fs::rename(&temporary, path));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        return result.map_err(|e| e.to_string());
    }
    Err("No se pudo reservar el archivo temporal de contadores".into())
}

/// Interfaz de terminal. Solo usa modelos ya instalados; cada acción pide permiso.
pub fn run_interactive(model: &str, counter_path: &Path) -> Result<(), String> {
    let models = Chat::models()?;
    if models.is_empty() {
        return Err(
            "No hay modelos locales en Ollama. Instala uno antes de iniciar el chat".into(),
        );
    }
    if !models.iter().any(|name| name == model) {
        return Err("El modelo no está instalado".into());
    }
    let mut chat = Chat::new(model);
    write_usage(counter_path, chat.usage)?;
    println!("Escribe tu mensaje. /tokens, /descargar, /web URL, /abrir URL, /crear RUTA, /salir");
    loop {
        let input = match line("Tú: ") {
            Ok(input) => input,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error.to_string()),
        };
        if input == "/salir" {
            break;
        }
        if input == "/tokens" {
            println!(
                "Tokens procesados: {} · generados: {}",
                chat.usage.prompt, chat.usage.generated
            );
            continue;
        }
        if input == "/descargar" {
            match chat.unload() {
                Ok(()) => println!("Ollama ha recibido la petición de liberar el modelo."),
                Err(e) => eprintln!("{}", terminal_safe(&e)),
            }
            continue;
        }
        if let Some(url) = input.strip_prefix("/web ") {
            if consent(&format!(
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
        if let Some(url) = input.strip_prefix("/abrir ") {
            let shown = url::Url::parse(url)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| url.to_owned());
            if consent(&format!("abrir {shown} en el navegador"))
                && let Err(error) = open_browser(url)
            {
                eprintln!("{}", terminal_safe(&error));
            }
            continue;
        }
        if let Some(path) = input.strip_prefix("/crear ") {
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
