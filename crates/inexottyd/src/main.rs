use std::path::PathBuf;

fn main() {
    let path = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(tty_ipc::default_socket);
    let listener = match tty_ipc::listen(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("inexottyd: {}: {e}", path.display());
            std::process::exit(1);
        }
    };
    inexottyd::Daemon::default().serve(&listener);
}
