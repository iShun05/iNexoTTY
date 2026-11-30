//! Bancos de los motores VT. Uso: `tty-bench <alacritty|ghostty> <caudal|memoria> [límite]`.

use std::{error::Error, hint::black_box, process::Command, time::Instant};

use tty_vt::{Frame, Size, VtEngine};

const SIZE: Size = Size { cols: 120, rows: 40 };
const CHUNK: usize = 64 * 1024;
const TOTAL: usize = 256 * 1024 * 1024;

fn engine(name: &str, scrollback: usize) -> Result<Box<dyn VtEngine>, Box<dyn Error>> {
    Ok(match name {
        "alacritty" => Box::new(tty_vt_alacritty::AlacrittyEngine::new(SIZE, scrollback)),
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

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match (args.first(), args.get(1).map(String::as_str)) {
        (Some(name), Some("caudal")) => throughput(name),
        (Some(name), Some("memoria")) => {
            let limit = args.get(2).map_or(Ok(10_000), |v| v.parse())?;
            memory(name, limit)
        }
        _ => Err("uso: tty-bench <alacritty|ghostty> <caudal|memoria> [límite]".into()),
    }
}
