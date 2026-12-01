#!/usr/bin/env python3
"""Mediciones reproducibles de iNexoTTY en macOS, con la app ya compilada.

Uso: source scripts/env.sh && cargo build --release -p tty-app && python3 scripts/medir.py [--ghostty]

Cada prueba abre su propia ventana, con carpeta personal, configuración y sesión
temporales; no toca la app instalada ni tus archivos. No uses el Mac mientras mide.
`--ghostty` repite el volcado en Ghostty (instalado en /Applications) con la misma rejilla.
"""
import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

APP = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release/inexotty"
GHOSTTY = Path("/Applications/Ghostty.app")
MEGABYTES = int(os.environ.get("INEXOTTY_MB", "200"))
ROUNDS = 5


def environment(work: Path, config: str, extra=None) -> dict:
    (work / "config.toml").write_text(config)
    env = {"HOME": str(work), "USER": "medida", "SHELL": "/bin/zsh", "PATH": "/usr/bin:/bin",
           "INEXOTTY_CONFIG": str(work / "config.toml"), "INEXOTTY_SESSION": str(work / "session.toml")}
    return env | (extra or {})


def shell(script: Path) -> str:
    return f'shell = ["/bin/sh", "{script}"]\n'


def wait_for(path: Path, seconds: float) -> bool:
    end = time.time() + seconds
    while time.time() < end:
        if path.exists() and path.read_text().strip().endswith("fin"):
            return True
        time.sleep(0.2)
    return False


def startup(work: Path) -> None:
    first, prompt = [], []
    for _ in range(7):
        out = subprocess.run([APP], env=environment(work, "", {"INEXOTTY_BENCH": "1"}), capture_output=True, text=True, timeout=30).stdout
        values = dict(line.split("=") for line in out.split())
        first.append(float(values["primer_fotograma_ms"]))
        prompt.append(float(values["prompt_ms"]))
    # La primera ejecución calienta cachés y se descarta.
    print(f"arranque (mediana de 6): primer fotograma {statistics.median(first[1:]):.0f} ms, prompt {statistics.median(prompt[1:]):.0f} ms")


def cpu_seconds(pid: int) -> float:
    text = subprocess.check_output(["ps", "-o", "time=", "-p", str(pid)], text=True).strip()
    total = 0.0
    for part in text.split(":"):
        total = total * 60 + float(part.replace(",", "."))
    return total


def rest(work: Path, name: str, session: str, lines: int) -> None:
    script = work / "quieto.sh"
    script.write_text(f"seq {lines}\nsleep 120\n")
    env = environment(work, shell(script))
    if session:
        (work / "session.toml").write_text(session)
    else:
        (work / "session.toml").unlink(missing_ok=True)
    app = subprocess.Popen([APP], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(8)
        before = cpu_seconds(app.pid)
        time.sleep(60)
        used = cpu_seconds(app.pid) - before
        memory = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(app.pid)], text=True)) / 1024
        print(f"reposo, {name}: {used / 60 * 100:.2f} % de CPU en 60 s, {memory:.0f} MB residentes")
    finally:
        app.terminate()
        app.wait(10)


def dump_script(work: Path, data: Path, result: Path) -> Path:
    script = work / "volcado.sh"
    script.write_text(f'sleep 2\nstty size > "{result}"\n/usr/bin/time -p cat "{data}" 2>> "{result}"\necho fin >> "{result}"\n')
    return script


def read_dump(result: Path):
    lines = result.read_text().split("\n")
    rows, cols = map(int, lines[0].split())
    real = next(float(l.split()[1].replace(",", ".")) for l in lines if l.startswith("real"))
    return rows, cols, MEGABYTES / real


def throughput(work: Path, ghostty: bool) -> None:
    data = work / "datos.txt"
    line = "\x1b[32m{:08d}\x1b[0m the quick brown fox jumps over the lazy dog áéíóú 0123456789\n"
    block = "".join(line.format(i) for i in range(14000)).encode()
    with data.open("wb") as handle:
        for _ in range(MEGABYTES * 1024 * 1024 // len(block)):
            handle.write(block)
    result = work / "volcado.txt"
    script = dump_script(work, data, result)
    ours, theirs, grid = [], [], (0, 0)
    # La primera ronda lee el archivo recién escrito y sale mucho más lenta: se descarta.
    subprocess.run([APP], env=environment(work, shell(script)), stdout=subprocess.DEVNULL, timeout=300)
    (work / "session.toml").unlink(missing_ok=True)
    for _ in range(ROUNDS):
        # Las dos terminales se alternan para repartir por igual la carga del equipo.
        result.unlink(missing_ok=True)
        subprocess.run([APP], env=environment(work, shell(script)), stdout=subprocess.DEVNULL, timeout=300)
        rows, cols, rate = read_dump(result)
        grid = (rows, cols)
        ours.append(rate)
        (work / "session.toml").unlink(missing_ok=True)
        if not ghostty:
            continue
        result.unlink(missing_ok=True)
        subprocess.run(["/usr/bin/open", "-na", str(GHOSTTY), "--args", "--config-default-files=false",
                        f"--window-width={grid[1]}", f"--window-height={grid[0]}", "--quit-after-last-window-closed=true",
                        "--window-save-state=never", "-e", "/bin/sh", str(script)], check=True)
        if not wait_for(result, 180):
            print("Ghostty no devolvió resultado (puede estar pidiendo confirmación): comparación omitida")
            ghostty = False
            continue
        rows, cols, rate = read_dump(result)
        theirs.append(rate)
        other = (cols, rows)
        time.sleep(2)

    def summary(rates):
        return f"{statistics.median(rates):.0f} MB/s (mediana de {len(rates)}; {min(rates):.0f}–{max(rates):.0f})"

    print(f"volcado de {MEGABYTES} MB en {grid[1]}×{grid[0]}: iNexoTTY {summary(ours)}")
    if theirs:
        print(f"volcado en Ghostty ({other[0]}×{other[1]}): {summary(theirs)}; "
              f"iNexoTTY alcanza el {statistics.median(ours) / statistics.median(theirs) * 100:.0f} %")


def main() -> None:
    if not APP.exists():
        sys.exit(f"compila antes la app: no existe {APP}")
    with tempfile.TemporaryDirectory(prefix="inexotty-medida-") as folder:
        work = Path(folder)
        startup(work)
        rest(work, "1 panel con 10 000 líneas", "", 10000)
        panes = "".join(f'[[tabs.tree.children]]\ncwd = "{work}"\n' for _ in range(2))
        rest(work, "barra lateral y 2 paneles",
             f'version = 1\nactive = 0\nsidebar = true\n[[tabs]]\nfocused = 0\n[tabs.tree]\naxis = "columns"\n{panes}', 10)
        throughput(work, "--ghostty" in sys.argv)


if __name__ == "__main__":
    main()
