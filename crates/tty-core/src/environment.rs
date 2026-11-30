//! Limpieza del entorno heredado antes de lanzar la shell.

/// Marcas de otra terminal o multiplexor que no valen en una sesión nueva.
const TERMINAL: [&str; 6] = ["TERM_SESSION_ID", "ITERM_SESSION_ID", "TMUX", "TMUX_PANE", "STY", "WINDOWID"];
/// Ajustes que un agente de programación pone en sus órdenes; si la app se abrió
/// desde una de ellas, la shell nueva no debe heredarlos.
const AGENT: [&str; 6] = ["AI_AGENT", "CLAUDECODE", "ANTHROPIC_BASE_URL", "GIT_EDITOR", "PAGER", "MANPAGER"];

/// Variables que hay que quitar, dadas las que se han heredado.
pub fn inherited_to_remove<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let names: Vec<&str> = names.into_iter().collect();
    let from_agent = names.iter().any(|n| matches!(*n, "CLAUDECODE" | "CLAUDE_CODE_CHILD_SESSION"));
    names
        .into_iter()
        .filter(|name| {
            TERMINAL.contains(name)
                || name.starts_with("GHOSTTY_")
                || (from_agent && (AGENT.contains(name) || name.starts_with("CLAUDE_")))
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_quita_lo_del_agente_si_viene_de_un_agente() {
        let normal = ["HOME", "PAGER", "GIT_EDITOR", "CLAUDE_CONFIG_DIR", "TMUX", "GHOSTTY_BIN_DIR"];
        assert_eq!(inherited_to_remove(normal), ["TMUX", "GHOSTTY_BIN_DIR"]);
        let agent = ["HOME", "PATH", "CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_MESSAGING_TOKEN", "PAGER", "LANG"];
        assert_eq!(inherited_to_remove(agent), ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_MESSAGING_TOKEN", "PAGER"]);
    }
}
