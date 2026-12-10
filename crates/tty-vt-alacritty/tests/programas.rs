//! Matriz de programas reales (tmux, vim, pegado, texto ancho) a través de PTY y sesión,
//! con el motor Alacritty para poder ejecutarse sin Zig. Se omiten los programas ausentes.
#![cfg(unix)]

use std::{process::Command as Std, time::{Duration, Instant}};

use tty_core::{input::{Key, Mods, encode_key, encode_paste}, session::{Session, Status}};
use tty_pty::Command;
use tty_vt::{Frame, Size};
use tty_vt_alacritty::AlacrittyEngine;

const SIZE: Size = Size { cols: 80, rows: 24 };

fn have(program: &str) -> bool {
    Std::new("sh").args(["-c", &format!("command -v {program}")]).output().is_ok_and(|o| o.status.success())
}

struct Terminal {
    session: Session,
    frame: Frame,
    status: Status,
}

impl Terminal {
    fn run(script: &str) -> Self {
        let mut command = Command::new("/bin/sh", &["-c", script]);
        command.env.push(("LANG".into(), "C.UTF-8".into()));
        command.env.push(("TERM".into(), "xterm-256color".into()));
        let session = Session::spawn(command, SIZE, |size| Ok(AlacrittyEngine::new(size, 1000)), || {}).unwrap();
        Self { session, frame: Frame::default(), status: Status::default() }
    }

    fn screen(&self) -> String {
        self.frame.rows.iter().map(|r| r.text()).collect::<Vec<_>>().join("\n")
    }

    fn wait(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        loop {
            self.status = self.session.snapshot(&mut self.frame);
            if done(self) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "sin «{what}»:\n{}", self.screen());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn see(&mut self, text: &str) {
        self.wait(text, |t| t.screen().contains(text));
    }

    fn key(&self, key: Key) {
        self.session.input(encode_key(key, Mods::default(), self.status.modes).unwrap());
    }

    fn type_text(&self, text: &str) {
        self.session.input(text.as_bytes().to_vec());
    }
}

#[test]
fn pegado_con_delimitadores_llega_intacto() {
    let mut t = Terminal::run("printf '\\033[?2004h'; cat -v");
    t.wait("pegado delimitado", |t| t.status.modes.bracketed_paste);
    t.session.input(encode_paste("uno\ndos ñ 漢\x1b[201~", t.status.modes));
    // El ESC incrustado se elimina: solo queda el delimitador final real.
    t.see("^[[200~uno\ndos ñ 漢[201~^[[201~");
}

#[test]
fn texto_ancho_pasa_por_el_pty_y_vim() {
    if !have("vim") {
        return;
    }
    let file = std::env::temp_dir().join(format!("inexotty-matriz-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut t = Terminal::run(&format!("vim -N -u NONE -i NONE '{}'; echo cerrado", file.display()));
    t.see("~");
    t.type_text("i漢字 ñ 😀 e\u{301}");
    t.see("漢字 ñ 😀");
    t.key(Key::Escape);
    t.type_text(":wq");
    t.key(Key::Enter);
    t.see("cerrado");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "漢字 ñ 😀 e\u{301}\n");
    std::fs::remove_file(file).unwrap();
}

#[test]
fn tmux_divide_el_panel_y_dibuja_bordes() {
    if !have("tmux") {
        return;
    }
    let socket = format!("inx{}", std::process::id());
    let mut t = Terminal::run(&format!("tmux -f /dev/null -L {socket} new-session 'echo uno-tmux; sleep 30'; echo cerrado"));
    t.see("uno-tmux");
    assert!(t.status.modes.alt_screen);
    t.type_text("\x02%"); // Ctrl-b %
    t.see("│");
    t.type_text("echo dos-tmux\r");
    t.see("dos-tmux");
    // Redimensionar: tmux debe repintar con el nuevo tamaño.
    t.session.resize(Size { cols: 100, rows: 30 });
    t.wait("repintado", |t| t.frame.rows.len() == 30 && t.frame.rows[0].text().find('│').is_some_and(|byte| t.frame.rows[0].text()[..byte].chars().count() >= 45));
    // tmux aplaza el ioctl de tamaño del PTY de cada panel unos cientos de ms tras repintar.
    std::thread::sleep(Duration::from_millis(800));
    t.type_text("stty size\r");
    t.see("29 49");
    let _ = Std::new("tmux").args(["-L", &socket, "kill-server"]).status();
    t.see("cerrado");
}
