//! Paleta de órdenes: filtrado y selección.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewTab,
    SplitRight,
    SplitDown,
    ClosePane,
    NextTab,
    PreviousTab,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    Copy,
    Paste,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenConfig,
    Search,
    PreviousPrompt,
    NextPrompt,
    NextTheme,
    ToggleSidebar,
    NewClaude,
    NewCodex,
    NewAntigravity,
    NewGemini,
    NewOpenCode,
    NewOllama,
    ExtractContext,
    RenameTab,
    MoveTabLeft,
    MoveTabRight,
    ShowUsage,
    NextPending,
    ToggleMaximize,
    ReopenTab,
    RevealFolder,
    CopyFolder,
    Broadcast,
    Record,
    CopyLastOutput,
    ToBase64,
    FromBase64,
    ToUrl,
    FromUrl,
    ToHex,
    FromHex,
    Sha256,
    SetTarget,
    SetLhost,
    SendToAgent,
    Dictate,
    /// Fragmento por su posición en la lista de la paleta.
    Snippet(usize),
}

/// Orden, nombre visible y atajo de macOS.
pub const ACTIONS: [(Action, &str, &str); 51] = [
    (Action::NewTab, "Nueva pestaña", "⌘T"),
    (Action::SplitRight, "Dividir a la derecha", "⌘D"),
    (Action::SplitDown, "Dividir abajo", "⇧⌘D"),
    (Action::ClosePane, "Cerrar panel", "⌘W"),
    (Action::NextTab, "Pestaña siguiente", "⇧⌘]"),
    (Action::PreviousTab, "Pestaña anterior", "⇧⌘["),
    (Action::FocusLeft, "Ir al panel izquierdo", "⌥⌘←"),
    (Action::FocusRight, "Ir al panel derecho", "⌥⌘→"),
    (Action::FocusUp, "Ir al panel de arriba", "⌥⌘↑"),
    (Action::FocusDown, "Ir al panel de abajo", "⌥⌘↓"),
    (Action::Copy, "Copiar", "⌘C"),
    (Action::Paste, "Pegar", "⌘V"),
    (Action::ZoomIn, "Letra más grande", "⌘+"),
    (Action::ZoomOut, "Letra más pequeña", "⌘−"),
    (Action::ZoomReset, "Tamaño de letra original", "⌘0"),
    (Action::OpenConfig, "Abrir configuración", "⌘,"),
    (Action::Search, "Buscar en el historial", "⌘F"),
    (Action::PreviousPrompt, "Ir a la orden anterior", "⌘↑"),
    (Action::NextPrompt, "Ir a la orden siguiente", "⌘↓"),
    (Action::NextTheme, "Cambiar de tema", ""),
    (Action::ToggleSidebar, "Mostrar u ocultar la barra de sesiones", "⌘B"),
    (Action::NewClaude, "Nueva sesión de Claude Code", ""),
    (Action::NewCodex, "Nueva sesión de Codex", ""),
    (Action::NewAntigravity, "Nueva sesión de Antigravity", ""),
    (Action::NewGemini, "Nueva sesión de Gemini", ""),
    (Action::NewOpenCode, "Nueva sesión de opencode", ""),
    (Action::NewOllama, "Nueva sesión de Ollama (modelo local)", ""),
    (Action::ExtractContext, "Extraer el contexto del panel (copiar y guardar)", ""),
    (Action::RenameTab, "Renombrar pestaña", ""),
    (Action::MoveTabLeft, "Mover pestaña a la izquierda", ""),
    (Action::MoveTabRight, "Mover pestaña a la derecha", ""),
    (Action::ShowUsage, "Uso de agentes (tokens y cuota)", ""),
    (Action::NextPending, "Ir a la sesión que te necesita", "⇧⌘A"),
    (Action::ToggleMaximize, "Ampliar o restaurar el panel", "⇧⌘⏎"),
    (Action::ReopenTab, "Reabrir lo último cerrado", "⇧⌘T"),
    (Action::RevealFolder, "Mostrar la carpeta del panel en Finder", ""),
    (Action::CopyFolder, "Copiar la ruta de la carpeta del panel", ""),
    (Action::Broadcast, "Escribir en todos los paneles de la pestaña", "⇧⌘I"),
    (Action::Record, "Grabar el panel en un archivo de texto", "⇧⌘R"),
    (Action::CopyLastOutput, "Copiar la salida de la última orden", "⇧⌘O"),
    (Action::ToBase64, "Codificar en Base64 (selección o portapapeles)", ""),
    (Action::FromBase64, "Decodificar Base64", ""),
    (Action::ToUrl, "Codificar para URL", ""),
    (Action::FromUrl, "Decodificar URL", ""),
    (Action::ToHex, "Codificar en hexadecimal", ""),
    (Action::FromHex, "Decodificar hexadecimal", ""),
    (Action::Sha256, "Calcular SHA-256", ""),
    (Action::SetTarget, "Fijar la IP del objetivo ($IP) con la selección", ""),
    (Action::SetLhost, "Fijar tu IP ($LHOST) con la selección", ""),
    (Action::SendToAgent, "Enviar la selección o la última salida a un agente", "⇧⌘E"),
    (Action::Dictate, "Dictar con el micrófono a la IA del panel", "⇧⌘M"),
];

/// Minúsculas sin tildes, para que «pestana» encuentre «Pestaña».
fn fold(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase).map(|c| match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'ñ' => 'n',
        other => other,
    })
}

#[derive(Clone, Debug, Default)]
pub struct Palette {
    pub query: String,
    pub selected: usize,
    /// Nombres de los fragmentos que se ofrecen después de las órdenes.
    pub snippets: Vec<String>,
}

impl Palette {
    /// Órdenes que coinciden: primero las que contienen el texto, luego sus letras en orden.
    pub fn matches(&self) -> Vec<(Action, String, &'static str)> {
        let query: String = fold(self.query.trim()).collect();
        let (mut direct, mut loose) = (Vec::new(), Vec::new());
        let entries = ACTIONS.iter().map(|&(a, n, k)| (a, n.to_owned(), k)).chain(
            self.snippets.iter().enumerate().map(|(i, name)| (Action::Snippet(i), format!("Fragmento: {name}"), "")),
        );
        for entry in entries {
            let name: String = fold(&entry.1).collect();
            if name.contains(&query) {
                direct.push(entry);
            } else {
                let mut letters = name.chars();
                if query.chars().filter(|c| !c.is_whitespace()).all(|q| letters.any(|n| n == q)) {
                    loose.push(entry);
                }
            }
        }
        direct.extend(loose);
        direct
    }

    pub fn edit(&mut self, change: impl FnOnce(&mut String)) {
        change(&mut self.query);
        self.selected = 0;
    }

    pub fn step(&mut self, delta: isize) {
        let count = self.matches().len() as isize;
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count) as usize;
        }
    }

    pub fn chosen(&self) -> Option<Action> {
        self.matches().get(self.selected).map(|m| m.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtra_sin_tildes_y_por_letras() {
        let mut p = Palette::default();
        assert_eq!(p.matches().len(), ACTIONS.len());
        p.edit(|q| q.push_str("PESTANA"));
        assert_eq!(p.chosen(), Some(Action::NewTab));
        assert_eq!(p.matches().len(), 7, "también las que hablan de la pestaña");
        p.edit(|q| *q = "dvab".into());
        assert_eq!(p.chosen(), Some(Action::SplitDown));
        p.edit(|q| *q = "zzz".into());
        assert_eq!(p.chosen(), None);
        p.step(1);
        assert_eq!(p.selected, 0);
    }

    #[test]
    fn el_dictado_se_encuentra_por_su_nombre() {
        let mut p = Palette::default();
        p.edit(|q| *q = "dictar".into());
        assert_eq!(p.chosen(), Some(Action::Dictate));
    }

    #[test]
    fn seleccion_circular_y_reinicio() {
        let mut p = Palette::default();
        p.step(-1);
        assert_eq!(p.chosen(), Some(Action::Dictate));
        let mut p = Palette { snippets: vec!["nmap".into()], ..Palette::default() };
        p.edit(|q| q.push_str("fragmento nmap"));
        assert_eq!(p.chosen(), Some(Action::Snippet(0)));
        p.edit(|q| q.push('c'));
        assert_eq!(p.selected, 0);
    }
}
