//! Agentes de IA en los paneles: detección, estado y contenido de la barra lateral.
//! Todo se deduce en local del programa en primer plano y de su actividad.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{ecosystem::Dossier, layout::PaneId, search::fold};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Codex,
    Antigravity,
    Gemini,
    OpenCode,
    /// Modelos locales de Ollama; se abren en una terminal de chat con el modelo elegible.
    Ollama,
}

impl Agent {
    pub const ALL: [Self; 6] = [Self::Claude, Self::Codex, Self::Antigravity, Self::Gemini, Self::OpenCode, Self::Ollama];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Gemini => "Gemini",
            Self::OpenCode => "opencode",
            Self::Ollama => "Ollama",
        }
    }

    /// Orden con la que se lanza.
    pub fn command(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "agy",
            Self::Gemini => "gemini",
            Self::OpenCode => "opencode",
            Self::Ollama => "ollama",
        }
    }

    /// Línea que se escribe en la shell. Con `bell`, Claude Code toca la campana al
    /// terminar o pedir permiso: solo en esa sesión, sin cambiar sus ajustes. Los
    /// demás usan su propio comportamiento (Codex ya toca la campana por defecto).
    pub fn launch_line(self, bell: bool) -> String {
        match self {
            Self::Claude if bell => format!("{} --settings '{{\"preferredNotifChannel\":\"terminal_bell\"}}'", self.command()),
            _ => self.command().to_owned(),
        }
    }

    /// Monograma propio (no son los logotipos de cada producto).
    pub fn monogram(self) -> char {
        match self {
            Self::Claude => 'C',
            Self::Codex => 'X',
            Self::Antigravity => 'A',
            Self::Gemini => 'G',
            Self::OpenCode => 'D',
            Self::Ollama => 'O',
        }
    }

    pub fn color(self) -> (u8, u8, u8) {
        match self {
            Self::Claude => (217, 119, 87),
            Self::Codex => (130, 170, 255),
            Self::Antigravity => (120, 200, 160),
            Self::Gemini => (180, 140, 240),
            Self::OpenCode => (200, 200, 200),
            Self::Ollama => (240, 190, 110),
        }
    }

    /// Reconoce el agente por la línea de órdenes del programa en primer plano.
    pub fn detect(argv: &[String]) -> Option<Self> {
        let base = |arg: &String| {
            let name = arg.rsplit(['/', '\\']).next().unwrap_or(arg);
            [".js", ".mjs", ".exe"].iter().fold(name, |n, suffix| n.strip_suffix(suffix).unwrap_or(n)).to_owned()
        };
        let mut name = base(argv.first()?);
        // Agentes en JavaScript: lo que identifica es el guion que se ejecuta.
        if matches!(name.as_str(), "node" | "bun" | "deno") {
            name = base(argv.iter().skip(1).find(|a| !a.starts_with('-'))?);
        }
        // `ollama serve` y los demás subcomandos no son una conversación: solo `ollama run`.
        if name == "ollama" {
            return argv.iter().skip(1).find(|a| !a.starts_with('-')).is_some_and(|a| a == "run").then_some(Self::Ollama);
        }
        Self::ALL
            .into_iter()
            .find(|agent| agent.command() == name)
            .or_else(|| (name == "antigravity").then_some(Self::Antigravity))
    }

    /// Está instalado en alguna de las carpetas.
    pub fn installed(self, directories: &[PathBuf]) -> bool {
        // En Windows los lanzadores suelen ser `.cmd` o `.exe`.
        let names: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
        directories.iter().any(|dir| names.iter().any(|ext| dir.join(format!("{}{ext}", self.command())).is_file()))
    }
}

/// Carpetas habituales: las apps abiertas desde el Finder no reciben el `PATH` de la shell.
pub fn search_directories(home: &Path, path: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::env::split_paths(path).collect();
    for extra in [".local/bin", ".bun/bin", ".npm-global/bin", ".opencode/bin", ".cargo/bin"] {
        out.push(home.join(extra));
    }
    out.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Working,
    /// El agente está quieto: probablemente espera una respuesta.
    Waiting,
    /// El programa pidió atención (campana o notificación) y aún no se le ha respondido.
    Attention,
}

/// Sin salida durante este tiempo se considera que espera.
pub const QUIET: Duration = Duration::from_millis(2500);
/// La salida justo después de teclear es el eco, no trabajo.
const ECHO: Duration = Duration::from_millis(600);

/// Estimación por actividad: puede equivocarse con un agente que piensa en silencio.
pub fn classify(now: Instant, last_output: Option<Instant>, last_input: Option<Instant>) -> State {
    let Some(output) = last_output else { return State::Waiting };
    let echo = last_input.is_some_and(|input| output.saturating_duration_since(input) < ECHO);
    if !echo && now.saturating_duration_since(output) < QUIET { State::Working } else { State::Waiting }
}

/// Nombre del proyecto: la carpeta que contiene `.git`, o la propia carpeta.
pub fn project_name(dir: &Path, home: &Path) -> String {
    let root = dir.ancestors().take_while(|a| *a != home).find(|a| a.join(".git").exists()).unwrap_or(dir);
    if root == home {
        return "~".into();
    }
    root.file_name().map_or_else(|| "/".into(), |n| n.to_string_lossy().into_owned())
}

/// Tiempo breve: `ahora`, `12 min`, `3 h`. Sin segundos para no redibujar cada uno.
pub fn ago(elapsed: Duration) -> String {
    match elapsed.as_secs() {
        0..60 => "ahora".into(),
        s @ 60..3600 => format!("{} min", s / 60),
        s => format!("{} h", s / 3600),
    }
}

/// Una sesión (un panel) tal como la ve la barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub pane: PaneId,
    pub project: String,
    pub title: String,
    pub agent: Option<Agent>,
    /// Para agentes y para cualquier panel que pida atención.
    pub state: Option<State>,
    pub since: String,
    pub focused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Waiting,
    Working,
}

impl Filter {
    pub const ALL: [Self; 3] = [Self::All, Self::Waiting, Self::Working];

    fn accepts(self, entry: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::Waiting => matches!(entry.state, Some(State::Waiting | State::Attention)),
            Self::Working => entry.state == Some(State::Working),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideAction {
    GlobalUsage,
    /// Ajustes de una terminal: modelo, internet, equipo, plugins, nombre, consumo y cierre.
    SessionMenu(PaneId),
    /// Copia y guarda todo lo hablado y los resultados de la terminal.
    ExtractContext(PaneId),
    /// Cierra la terminal desde la barra.
    CloseSession(PaneId),
    /// Descarga de memoria los modelos que Ollama tiene cargados.
    UnloadModels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Filtros con el número de sesiones de cada uno.
    Filters([usize; 3]),
    Search,
    Project(String),
    Session(Entry),
    /// Aviso cuando no queda ninguna sesión que mostrar.
    Empty,
    NewSession,
    Launch(Agent),
    /// Cabecera y entradas de iRelevo.
    Relay,
    Dossier(Dossier),
    Heading(String),
    Control(SideAction, String),
    /// Medidor de tokens en vivo.
    Meter(MeterRow),
}

/// Medidor de tokens en vivo, siempre a la vista en la barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterRow {
    /// Cifra principal: `1,2 k tok/min`.
    pub value: String,
    /// Reparto por agente.
    pub detail: String,
    /// Nota opcional (memoria de Ollama); vacía si no hay.
    pub note: String,
    /// Tokens por minuto en cada muestra, de la más antigua a la más reciente.
    pub points: Vec<u32>,
}

/// Siguiente sesión que espera al usuario. Primero las que pidieron atención y después los
/// agentes quietos; en cada grupo, la que más lleva esperando. `waiting` trae el panel, si
/// pidió atención y desde cuándo espera. Si el foco ya está en la cola, se pasa a la que sigue.
pub fn next_pending(waiting: &[(PaneId, bool, Instant)], focused: Option<PaneId>) -> Option<PaneId> {
    let mut queue = waiting.to_vec();
    queue.sort_by_key(|&(_, attention, since)| (!attention, since));
    let start = queue.iter().position(|q| Some(q.0) == focused).map_or(0, |at| at + 1);
    queue.iter().cycle().skip(start).take(queue.len()).map(|q| q.0).find(|&id| Some(id) != focused)
}

/// Contenido de la barra: cabecera, sesiones por proyecto y agentes que se pueden abrir.
pub fn sidebar_rows(entries: &[Entry], filter: Filter, query: &str, installed: &[Agent], dossiers: &[Dossier]) -> Vec<Row> {
    let counts = Filter::ALL.map(|f| entries.iter().filter(|e| f.accepts(e)).count());
    let mut rows = vec![Row::Filters(counts), Row::Search];
    let folded = |text: &str| text.chars().map(fold).collect::<String>();
    let wanted = folded(query.trim());
    let shown: Vec<&Entry> = entries
        .iter()
        .filter(|e| filter.accepts(e))
        .filter(|e| {
            let name = e.agent.map_or("", Agent::name);
            folded(&format!("{} {} {name}", e.project, e.title)).contains(&wanted)
        })
        .collect();
    // Los proyectos salen en el orden en que aparece su primera sesión.
    let mut projects: Vec<&str> = Vec::new();
    for entry in &shown {
        if !projects.contains(&entry.project.as_str()) {
            projects.push(&entry.project);
        }
    }
    for project in projects {
        rows.push(Row::Project(project.to_owned()));
        rows.extend(shown.iter().filter(|e| e.project == project).map(|e| Row::Session((*e).clone())));
    }
    if shown.is_empty() {
        rows.push(Row::Empty);
    }
    if !dossiers.is_empty() {
        rows.push(Row::Relay);
        rows.extend(dossiers.iter().cloned().map(Row::Dossier));
    }
    if !installed.is_empty() {
        rows.push(Row::NewSession);
        rows.extend(installed.iter().map(|&a| Row::Launch(a)));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn salta_primero_a_quien_pide_atencion_y_lleva_mas_tiempo() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let (quiet, late, early) = (1, 2, 3);
        let waiting = [(quiet, false, at(0)), (late, true, at(9)), (early, true, at(5))];
        assert_eq!(next_pending(&waiting, None), Some(early));
        assert_eq!(next_pending(&waiting, Some(early)), Some(late));
        assert_eq!(next_pending(&waiting, Some(late)), Some(quiet));
        assert_eq!(next_pending(&waiting, Some(quiet)), Some(early));
        assert_eq!(next_pending(&waiting[..1], Some(quiet)), None, "no hay otra a la que ir");
        assert_eq!(next_pending(&[], None), None);
    }

    #[test]
    fn orden_de_lanzamiento() {
        assert_eq!(Agent::Claude.launch_line(true), r#"claude --settings '{"preferredNotifChannel":"terminal_bell"}'"#);
        assert_eq!(Agent::Claude.launch_line(false), "claude");
        assert_eq!(Agent::Codex.launch_line(true), "codex");
    }

    #[test]
    fn detecta_agentes() {
        let found = |p: &[&str]| Agent::detect(&argv(p));
        assert_eq!(found(&["claude"]), Some(Agent::Claude));
        assert_eq!(found(&["/Users/a/.local/bin/codex", "-c", "x"]), Some(Agent::Codex));
        assert_eq!(found(&["agy"]), Some(Agent::Antigravity));
        assert_eq!(found(&["node", "--no-warnings", "/opt/homebrew/bin/gemini"]), Some(Agent::Gemini));
        assert_eq!(found(&["bun", "/x/opencode.js"]), Some(Agent::OpenCode));
        assert_eq!(found(&["ollama", "run", "qwen3"]), Some(Agent::Ollama));
        assert_eq!(found(&["/usr/local/bin/ollama", "run"]), Some(Agent::Ollama));
        assert_eq!(found(&["ollama", "serve"]), None);
        assert_eq!(found(&["ollama"]), None);
        let letters: Vec<char> = Agent::ALL.iter().map(|a| a.monogram()).collect();
        assert_eq!(Agent::Ollama.monogram(), 'O');
        assert!(letters.iter().enumerate().all(|(i, c)| !letters[..i].contains(c)), "cada agente tiene su letra");
        assert_eq!(found(&["node", "servidor.js"]), None);
        assert_eq!(found(&["vim", "claude"]), None);
        assert_eq!(found(&["node"]), None);
        assert_eq!(found(&[]), None);
    }

    #[test]
    fn estado_por_actividad() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(classify(at(0), None, None), State::Waiting);
        assert_eq!(classify(at(1000), Some(at(900)), None), State::Working);
        assert_eq!(classify(at(9000), Some(at(900)), None), State::Waiting);
        // Eco de lo que se teclea.
        assert_eq!(classify(at(1000), Some(at(950)), Some(at(900))), State::Waiting);
        assert_eq!(classify(at(3000), Some(at(2900)), Some(at(900))), State::Working);
    }

    #[test]
    fn nombres_de_proyecto_y_tiempos() {
        let root = std::env::temp_dir().join(format!("inexotty-proy-{}", std::process::id()));
        let deep = root.join("repo/src/ui");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(root.join("repo/.git")).unwrap();
        let home = Path::new("/nadie");
        assert_eq!(project_name(&deep, home), "repo");
        assert_eq!(project_name(&root, home), root.file_name().unwrap().to_str().unwrap());
        assert_eq!(project_name(&root, &root), "~");
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(ago(Duration::from_secs(59)), "ahora");
        assert_eq!(ago(Duration::from_secs(125)), "2 min");
        assert_eq!(ago(Duration::from_secs(7300)), "2 h");
    }

    fn entry(pane: PaneId, project: &str, title: &str, state: Option<State>) -> Entry {
        let agent = state.map(|_| Agent::Claude);
        Entry { pane, project: project.into(), title: title.into(), agent, state, since: String::new(), focused: false }
    }

    #[test]
    fn filas_agrupadas_filtradas_y_localizables() {
        let entries = [
            entry(1, "web", "Diseño", Some(State::Working)),
            entry(2, "app", "zsh", None),
            entry(3, "web", "Pruebas", Some(State::Waiting)),
        ];
        let rows = sidebar_rows(&entries, Filter::All, "", &[Agent::Codex], &[]);
        assert_eq!(rows[0], Row::Filters([3, 1, 1]));
        let panes: Vec<_> = rows.iter().filter_map(|r| match r { Row::Session(e) => Some(e.pane), _ => None }).collect();
        assert_eq!(panes, [1, 3, 2], "agrupadas por proyecto");
        assert_eq!(rows.last(), Some(&Row::Launch(Agent::Codex)));
        let waiting = sidebar_rows(&entries, Filter::Waiting, "", &[], &[]);
        assert_eq!(waiting.len(), 4);
        let found = sidebar_rows(&entries, Filter::All, "diseno", &[], &[]);
        assert!(matches!(&found[3], Row::Session(e) if e.pane == 1) && found.len() == 4);
        assert_eq!(sidebar_rows(&entries, Filter::All, "nada", &[], &[])[2], Row::Empty);
    }
}
