//! Bancos. Uso: `tty-bench <alacritty|ghostty> <caudal|memoria> [límite]`, o con un
//! archivo: `tty-bench ghostty motor|sesion|pty RUTA`.

use std::{error::Error, hint::black_box, process::Command, time::Instant};

use tty_vt::{Frame, Size, VtEngine};

const SIZE: Size = Size { cols: 120, rows: 40 };
const CHUNK: usize = 64 * 1024;
const TOTAL: usize = 256 * 1024 * 1024;

fn engine(name: &str, scrollback: usize) -> Result<Box<dyn VtEngine>, Box<dyn Error>> {
    Ok(match name {
        "alacritty" => Box::new(tty_vt_alacritty::AlacrittyEngine::new(SIZE, scrollback)),
        #[cfg(feature = "ghostty")]
        "ghostty" => Box::new(tty_vt_ghostty::GhosttyEngine::new(SIZE, scrollback)?),
        _ => return Err("motor desconocido".into()),
    })
}

/// Bloque de datos deterministas formado por líneas completas.
fn data(kind: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while out.len() < 4 * 1024 * 1024 {
        let line = match kind {
            "ascii" => format!("{i:08} the quick brown fox jumps over the lazy dog 0123456789 abcdefghij\r\n"),
            "color" => format!("\x1b[1;3{}m{i:08}\x1b[0m \x1b[38;5;{}mnivel\x1b[38;2;{};120;40m valor\x1b[0m listo\r\n", i % 8, i % 256, i % 256),
            _ => format!("{i:08} áéíóú ñ 漢字かな한글 😀🚀 e\u{301} ┌──┐ €\r\n"),
        };
        out.extend_from_slice(line.as_bytes());
        i += 1;
    }
    out
}

fn throughput(name: &str) -> Result<(), Box<dyn Error>> {
    for kind in ["ascii", "color", "unicode"] {
        let block = data(kind);
        for snapshots in [false, true] {
            let mut engine = engine(name, 10_000)?;
            let mut frame = Frame::default();
            let mut fed = 0;
            let start = Instant::now();
            while fed < TOTAL {
                for chunk in block.chunks(CHUNK) {
                    engine.feed(chunk);
                    if snapshots {
                        engine.update(&mut frame);
                    }
                }
                fed += block.len();
            }
            black_box((&frame, engine.take_replies()));
            let rate = fed as f64 / 1_048_576.0 / start.elapsed().as_secs_f64();
            println!("{name}\tcaudal\t{kind}\tinstantaneas={snapshots}\t{rate:.0}\tMiB/s");
        }
    }
    Ok(())
}

/// Memoria residente del proceso en MiB (Unix).
fn rss() -> Result<f64, Box<dyn Error>> {
    let out = Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output()?;
    Ok(String::from_utf8(out.stdout)?.trim().parse::<f64>()? / 1024.0)
}

fn memory(name: &str, limit: usize) -> Result<(), Box<dyn Error>> {
    let before = rss()?;
    let mut engine = engine(name, limit)?;
    for i in 0..20_000 {
        // Líneas que ocupan casi las 120 columnas.
        engine.feed(format!("{i:08} {}\r\n", "x".repeat(108)).as_bytes());
    }
    let used = rss()? - before;
    println!("{name}\tmemoria\tlimite={limit}\tlineas_guardadas={}\t{used:.1}\tMiB", engine.scrollback_len());
    Ok(())
}

/// Solo el análisis del motor, con el archivo ya en memoria.
fn engine_file(name: &str, path: &str) -> Result<(), Box<dyn Error>> {
    let data = std::fs::read(path)?;
    for chunk in [1024, CHUNK] {
        let mut engine = engine(name, 10_000)?;
        let mut frame = Frame::default();
        let start = Instant::now();
        for (i, part) in data.chunks(chunk).enumerate() {
            engine.feed(part);
            // Una instantánea cada 1 MiB, parecido a la cadencia de la interfaz.
            if i % (1024 * 1024 / chunk) == 0 {
                engine.update(&mut frame);
            }
        }
        report(name, &format!("motor trozos={chunk}"), data.len(), start);
    }
    Ok(())
}

fn report(name: &str, what: &str, bytes: usize, start: Instant) {
    let seconds = start.elapsed().as_secs_f64();
    println!("{name}\t{what}\t{seconds:.2} s\t{:.0} MiB/s", bytes as f64 / 1_048_576.0 / seconds);
}

/// `cat` a través del PTY sin analizar nada: techo del sistema.
fn pty_file(path: &str) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let spawned = tty_pty::spawn(&tty_pty::Command::new("/bin/cat", &[path]), SIZE.cols, SIZE.rows)?;
    let (mut bytes, mut chunks) = (0, 0usize);
    for chunk in spawned.output.iter() {
        bytes += chunk.len();
        chunks += 1;
    }
    report("pty", &format!("trozo medio={}", bytes / chunks.max(1)), bytes, start);
    Ok(())
}

/// `cat` por la sesión completa (PTY, hilos, motor e instantáneas), sin ventana.
#[cfg(feature = "ghostty")]
fn session_file(path: &str) -> Result<(), Box<dyn Error>> {
    let size = std::fs::metadata(path)?.len() as usize;
    let (sender, receiver) = std::sync::mpsc::channel();
    let start = Instant::now();
    let session = tty_core::session::Session::spawn(
        tty_pty::Command::new("/bin/cat", &[path]),
        SIZE,
        |size| tty_vt_ghostty::GhosttyEngine::new(size, 10_000).map_err(|e| e.to_string()),
        move || {
            let _ = sender.send(());
        },
    )?;
    let mut frame = Frame::default();
    while receiver.recv().is_ok() {
        if session.snapshot(&mut frame).exited.is_some() {
            break;
        }
    }
    report("ghostty", "sesion", size, start);
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match (args.first(), args.get(1).map(String::as_str)) {
        (Some(name), Some(mode @ ("motor" | "sesion" | "pty"))) => {
            let path = args.get(2).ok_or("falta la ruta del archivo")?;
            match mode {
                "motor" => engine_file(name, path),
                #[cfg(feature = "ghostty")]
                "sesion" => session_file(path),
                #[cfg(not(feature = "ghostty"))]
                "sesion" => Err("«sesion» necesita la característica ghostty".into()),
                _ => pty_file(path),
            }
        }
        (Some(name), Some("caudal")) => throughput(name),
        (Some(name), Some("memoria")) => {
            let limit = args.get(2).map_or(Ok(10_000), |v| v.parse())?;
            memory(name, limit)
        }
        _ => Err("uso: tty-bench <alacritty|ghostty> <caudal|memoria> [límite]".into()),
    }
}
