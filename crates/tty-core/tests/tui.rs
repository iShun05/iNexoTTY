//! Programas reales a través de PTY, motor y sesión, sin interfaz.
#![cfg(unix)]

use std::time::{Duration, Instant};

use tty_core::{
    input::{Key, Mods, encode_key},
    session::{Session, Status},
};
use tty_pty::Command;
use tty_vt::{Frame, Size};
use tty_vt_ghostty::GhosttyEngine;

const SIZE: Size = Size { cols: 80, rows: 24 };

struct Terminal {
    session: Session,
    frame: Frame,
    status: Status,
}

impl Terminal {
    fn run(script: &str) -> Self {
        Self::run_with(script, 1000)
    }

    fn run_with(script: &str, scrollback: usize) -> Self {
        let mut command = Command::new("/bin/sh", &["-c", script]);
        command.env.push(("LANG".into(), "es_ES.UTF-8".into()));
        let session = Session::spawn(
            command,
            SIZE,
            move |size| GhosttyEngine::new(size, scrollback).map_err(|e| e.to_string()),
            || {},
        )
        .unwrap();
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

    fn key(&self, key: Key, ctrl: bool) {
        let mods = Mods { ctrl, ..Mods::default() };
        self.session.input(encode_key(key, mods, self.status.modes).unwrap());
    }

    fn type_text(&self, text: &str) {
        self.session.input(text.as_bytes().to_vec());
    }
}

#[test]
fn salida_titulo_y_codigo() {
    let mut t = Terminal::run("printf '\\033]2;prueba\\007hola ñ 漢字\\n'; exit 3");
    t.wait("salida", |t| t.status.exited.is_some());
    assert!(t.screen().contains("hola ñ 漢字"));
    assert_eq!(t.status.title.as_deref(), Some("prueba"));
    assert_eq!(t.status.exited, Some(3));
}

#[test]
fn redimensionado_llega_al_programa() {
    let mut t = Terminal::run("echo listo; read x; stty size");
    t.see("listo");
    t.session.resize(Size { cols: 100, rows: 30 });
    t.wait("tamaño", |t| t.frame.rows.len() == 30);
    t.key(Key::Enter, false);
    t.see("30 100");
}

#[test]
fn avalancha_y_ctrl_c() {
    let mut t = Terminal::run("trap 'echo interrumpido; exit 0' INT; yes");
    t.see("y\ny");
    let start = Instant::now();
    t.key(Key::Char('c'), true);
    t.wait("fin", |t| t.status.exited.is_some());
    assert!(start.elapsed() < Duration::from_secs(3), "Ctrl+C tardó {:?}", start.elapsed());
}

#[test]
fn vim_edita_y_guarda() {
    let file = std::env::temp_dir().join(format!("inexotty-vim-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut t = Terminal::run(&format!("vim -N -u NONE -i NONE '{}'; echo cerrado", file.display()));
    t.wait("vim", |t| t.status.modes.alt_screen && t.screen().contains('~'));
    t.type_text("iescrito en vim");
    t.see("escrito en vim");
    t.key(Key::Escape, false);
    t.type_text(":wq");
    t.key(Key::Enter, false);
    t.see("cerrado");
    assert!(!t.status.modes.alt_screen);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "escrito en vim\n");
    std::fs::remove_file(file).unwrap();
}

#[test]
fn less_pagina_y_sale() {
    let mut t = Terminal::run("seq 1 200 | less; echo cerrado");
    t.see("23");
    t.key(Key::Char(' '), false);
    t.see("46");
    t.type_text("q");
    t.see("cerrado");
}

#[test]
fn top_dibuja_y_sale() {
    let mut t = Terminal::run("top; echo cerrado");
    t.see("PID");
    t.type_text("q");
    t.wait("fin", |t| t.status.exited.is_some());
}

#[test]
fn historial_y_desplazamiento() {
    let mut t = Terminal::run("seq 1 100; echo fin; read x");
    t.see("fin");
    t.session.scroll(-1000);
    t.wait("inicio", |t| t.status.scroll_offset > 0 && t.frame.rows[0].text() == "1");
    t.session.scroll_to_bottom();
    t.wait("final", |t| t.status.scroll_offset == 0 && t.screen().contains("fin"));
}

#[test]
fn las_filas_sin_dibujar_siguen_marcadas() {
    // Con la ventana tapada se pide la pantalla pero no se llega a dibujar.
    let mut t = Terminal::run("echo uno; read x");
    t.see("uno");
    assert!(t.frame.rows[0].dirty);
    t.status = t.session.snapshot(&mut t.frame);
    assert!(t.frame.rows[0].dirty, "se perdió la marca de una fila no dibujada");
    // Tras dibujar, la interfaz la limpia y no vuelve si nada cambia.
    t.frame.rows.iter_mut().for_each(|r| r.dirty = false);
    t.session.snapshot(&mut t.frame);
    assert!(!t.frame.rows[0].dirty);
}

#[test]
fn una_avalancha_publica_a_ritmo_de_pantalla() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    // Muchas escrituras pequeñas, como las que entrega el PTY de macOS.
    let command = Command::new("/bin/sh", &["-c", "i=0; while [ $i -lt 20000 ]; do echo linea-$i; i=$((i+1)); done; echo fin"]);
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&wakes);
    let (sender, receiver) = std::sync::mpsc::channel();
    let start = Instant::now();
    let session = Session::spawn(command, SIZE, |size| GhosttyEngine::new(size, 100).map_err(|e| e.to_string()), move || {
        counter.fetch_add(1, Ordering::SeqCst);
        // Al terminar la prueba ya no hay quien escuche.
        let _ = sender.send(());
    })
    .unwrap();
    let mut frame = Frame::default();
    loop {
        receiver.recv_timeout(Duration::from_secs(20)).unwrap();
        if session.snapshot(&mut frame).exited.is_some() {
            break;
        }
    }
    let allowed = start.elapsed().as_millis() as usize / 8 + 5;
    let seen = wakes.load(Ordering::SeqCst);
    assert!(seen <= allowed, "{seen} publicaciones, máximo {allowed}");
    assert!(frame.rows.iter().any(|r| r.text() == "fin"), "falta la última línea");
}

#[test]
fn extraer_todo_el_texto_del_panel_incluido_el_historial() {
    // Más líneas que filas: las primeras ya están en el historial, y una línea larga se parte por el ancho.
    let mut t = Terminal::run("i=0; while [ $i -lt 120 ]; do echo linea-$i; i=$((i+1)); done; echo $(printf 'x%.0s' $(seq 1 200)); echo fin; read x; sleep 30");
    t.see("fin");
    let text = t.session.text().expect("la sesión contesta");
    assert!(text.starts_with("linea-0\nlinea-1\n"), "empieza por el principio del historial: {:?}", &text[..40.min(text.len())]);
    assert!(text.contains("linea-119\n"));
    assert!(text.contains(&"x".repeat(200)), "la línea partida por el ancho vuelve a unirse");
    assert!(text.ends_with("fin"), "sin líneas vacías al final");
}

#[test]
fn directorio_y_programa_en_primer_plano() {
    let mut t = Terminal::run("printf '\\033]7;file://h/usr/share\\007'; echo listo; read x; sleep 30");
    t.see("listo");
    assert_eq!(t.status.cwd.as_deref(), Some(std::path::Path::new("/usr/share")));
    assert!(!t.session.busy(), "la shell sola no cuenta como ocupada");
}

#[test]
fn ocupada_con_un_programa_en_primer_plano() {
    // Una shell interactiva pone cada orden en su propio grupo de primer plano.
    let command = Command::new("/bin/sh", &["-i"]);
    let session = Session::spawn(command, SIZE, |size| GhosttyEngine::new(size, 100).map_err(|e| e.to_string()), || {}).unwrap();
    let t = Terminal { session, frame: Frame::default(), status: Status::default() };
    std::thread::sleep(Duration::from_millis(300));
    assert!(!t.session.busy());
    // `sleep` no escribe nada: solo se sabe preguntando.
    t.type_text("sleep 20\n");
    let start = Instant::now();
    while !t.session.busy() {
        assert!(start.elapsed() < Duration::from_secs(5), "no figura como ocupada");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn cerrar_la_sesion_termina_el_programa_en_marcha() {
    let command = Command::new("/bin/sh", &["-i"]);
    let session = Session::spawn(command, SIZE, |size| GhosttyEngine::new(size, 100).map_err(|e| e.to_string()), || {}).unwrap();
    let mut t = Terminal { session, frame: Frame::default(), status: Status::default() };
    let pid_file = std::env::temp_dir().join(format!("inexotty-pid-{}", std::process::id()));
    let _ = std::fs::remove_file(&pid_file);
    std::thread::sleep(Duration::from_millis(300));
    // Un programa silencioso en primer plano debe terminar al cerrar la sesión.
    t.type_text(&format!("/bin/sh -c 'echo $$ > {}; exec sleep 30'\n", pid_file.display()));
    t.wait("pid", |_| std::fs::read_to_string(&pid_file).is_ok_and(|s| s.ends_with('\n')));
    let pid = std::fs::read_to_string(&pid_file).unwrap().trim().to_owned();
    let alive = || std::process::Command::new("/bin/kill").args(["-0", &pid]).stderr(std::process::Stdio::null()).status().unwrap().success();
    assert!(alive());
    drop(t);
    let start = Instant::now();
    while alive() {
        assert!(start.elapsed() < Duration::from_secs(5), "el programa {pid} sigue vivo");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::remove_file(pid_file).unwrap();
}

#[test]
fn encoger_el_panel_conserva_lo_escrito() {
    let mut t = Terminal::run("echo marca; printf 'linea1\\nlinea2\\n$ '; read x");
    t.see("linea2");
    t.session.resize(Size { cols: 80, rows: 10 });
    t.wait("tamaño", |t| t.frame.rows.len() == 10);
    assert!(t.screen().contains("marca\nlinea1\nlinea2"), "{}", t.screen());
}

#[test]
fn buscar_en_el_historial() {
    let mut t = Terminal::run("i=1; while [ $i -le 200 ]; do echo fila-$i; [ $i = 5 -o $i = 90 ] && echo AGÚJA-$i; i=$((i+1)); done; echo fin; read x");
    t.see("fin");
    t.session.find("aguja", true);
    t.wait("la más reciente", |t| t.status.found.is_some_and(|f| (f.current, f.total) == (2, 2)) && t.screen().contains("AGÚJA-90"));
    t.session.find("aguja", true);
    t.wait("la anterior", |t| t.status.found.is_some_and(|f| f.current == 1) && t.screen().contains("AGÚJA-5"));
    t.session.find("no existe", true);
    t.wait("nada", |t| t.status.found.is_some_and(|f| f.total == 0) && t.status.scroll_offset == 0);
    t.session.end_search();
    t.wait("fin de búsqueda", |t| t.status.found.is_none() && t.screen().contains("fin"));
}

#[test]
fn saltar_entre_ordenes() {
    let script = "for n in uno dos tres; do printf '\\033]133;A\\007> %s\\n' $n; seq 1 60; done; echo fin; read x";
    let mut t = Terminal::run(script);
    t.see("fin");
    for expected in ["> tres", "> dos", "> uno"] {
        t.session.jump_to_prompt(true);
        t.wait(expected, |t| t.frame.rows[0].text() == expected);
    }
    t.session.jump_to_prompt(false);
    t.wait("siguiente", |t| t.frame.rows[0].text() == "> dos");
}

#[test]
fn buscar_en_un_historial_grande_es_rapido() {
    let mut t = Terminal::run_with("seq 1 20000; echo fin; read x", 10_000);
    t.see("fin");
    let start = Instant::now();
    t.session.find("19999", true);
    t.wait("resultado", |t| t.status.found.is_some_and(|f| f.total == 1));
    let elapsed = start.elapsed();
    println!("búsqueda en 10000 líneas: {elapsed:?}");
    assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");
}

#[test]
fn integracion_de_zsh_marca_ordenes_y_directorio() {
    if !std::path::Path::new("/bin/zsh").exists() {
        eprintln!("OMITIDA: sin zsh");
        return;
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/shell-integration.zsh");
    // `-f` evita la configuración del usuario.
    let mut command = Command::new("/bin/zsh", &["-f", "-i"]);
    command.env.push(("TERM_PROGRAM".into(), "iNexoTTY".into()));
    let session = Session::spawn(command, SIZE, |size| GhosttyEngine::new(size, 100).map_err(|e| e.to_string()), || {}).unwrap();
    let mut t = Terminal { session, frame: Frame::default(), status: Status::default() };
    t.type_text(&format!("PS1='$ '; source '{script}'\n"));
    t.type_text("cd /usr/share\necho uno\nseq 1 60\necho FI''N\n");
    // El eco de lo tecleado no vale como señal: se espera la salida de la última
    // orden y el prompt siguiente.
    t.wait("directorio", |t| {
        let lines: Vec<String> = t.frame.rows.iter().map(|r| r.text()).filter(|l| !l.is_empty()).collect();
        t.status.cwd.as_deref() == Some(std::path::Path::new("/usr/share")) && lines.ends_with(&["FIN".into(), "$".into()])
    });
    for expected in ["$ seq 1 60", "$ echo uno"] {
        t.session.jump_to_prompt(true);
        t.wait(expected, |t| t.frame.rows[0].text() == expected);
    }
}

#[test]
fn reconoce_el_agente_en_primer_plano() {
    use tty_core::agents::Agent;

    // Un programa real que se anuncia con el nombre de un agente.
    let dir = std::env::temp_dir().join(format!("inexotty-agente-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("claude");
    let _ = std::fs::remove_file(&fake);
    std::os::unix::fs::symlink("/bin/sleep", &fake).unwrap();
    let command = Command::new("/bin/sh", &["-i"]);
    let session = Session::spawn(command, SIZE, |size| GhosttyEngine::new(size, 100).map_err(|e| e.to_string()), || {}).unwrap();
    let mut t = Terminal { session, frame: Frame::default(), status: Status::default() };
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(t.session.foreground(), None);
    t.type_text(&format!("{} 20\n", fake.display()));
    let start = Instant::now();
    let argv = loop {
        if let Some(argv) = t.session.foreground() {
            break argv;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "sin programa en primer plano");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(Agent::detect(&argv), Some(Agent::Claude), "{argv:?}");
    assert_eq!(argv.len(), 2, "no debe incluir el entorno: {} elementos", argv.len());
    t.status = t.session.snapshot(&mut t.frame);
    assert!(t.status.last_output.is_some());
    t.key(Key::Char('c'), true);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn una_orden_larga_avisa_al_terminar_y_una_corta_no() {
    // Marcas como las de la integración de zsh: corta primero, larga después.
    let script = "printf '\\033]133;C\\007\\033]133;D\\007corta\\n'; sleep 1; printf '\\033]133;C\\007'; sleep 10.3; printf '\\033]133;D\\007larga\\n'; read x";
    let mut t = Terminal::run(script);
    t.see("corta");
    assert_eq!(t.status.alerts, 0);
    std::thread::sleep(Duration::from_secs(5));
    t.see("larga");
    assert_eq!(t.status.alerts, 1);
    assert!(t.status.notice.as_deref().is_some_and(|n| n.starts_with("Orden terminada (10 s")), "{:?}", t.status.notice);
}

#[test]
fn grabar_un_panel_deja_texto_plano() {
    let dir = std::env::temp_dir().join(format!("inexotty-grab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("g.txt");
    let _ = std::fs::remove_file(&path);
    let mut t = Terminal::run("read x; printf '\\033[1;32mnmap terminado\\033[0m\\r\\n'; read y");
    t.session.record(Some((path.clone(), "# prueba\n".into()))).unwrap();
    t.type_text("\r");
    t.see("nmap terminado");
    t.session.record(None).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# prueba\n\nnmap terminado\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn copiar_la_salida_de_la_ultima_orden_real() {
    // Simula la integración: marca de prompt, orden, salida y prompt nuevo.
    let script = "printf '\\033]133;A\\007$ ls\\nuno\\ndos\\n\\033]133;A\\007$ '; read x";
    let mut t = Terminal::run(script);
    t.see("dos");
    t.wait("salida", |t| t.session.last_output().as_deref() == Some("uno\ndos"));
}

#[test]
fn un_programa_marca_un_hipervinculo_osc8() {
    let mut t = Terminal::run("printf 'ver \\033]8;;https://docs.rs/x\\033\\\\docs\\033]8;;\\033\\\\ fin\\n'; read x");
    t.see("ver docs fin");
    let row = t.frame.rows.iter().position(|r| r.text().contains("ver docs")).unwrap() as u16;
    assert!(t.frame.rows[usize::from(row)].cells[4].link && !t.frame.rows[usize::from(row)].cells[0].link);
    assert_eq!(t.session.hyperlink(5, row).as_deref(), Some("https://docs.rs/x"));
    assert_eq!(t.session.hyperlink(0, row), None);
}
