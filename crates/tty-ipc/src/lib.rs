//! Canal local entre procesos de iNexoTTY: socket Unix con permisos estrictos
//! y mensajes JSON con prefijo de longitud. Solo Unix; Windows (pipes) queda pendiente.
#![cfg(unix)]

use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};

use serde::{Serialize, de::DeserializeOwned};

/// Tamaño máximo de un mensaje; protege de longitudes falsas antes de reservar memoria.
pub const MAX_FRAME: usize = 1 << 20;

fn denied(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, msg.to_owned())
}

fn euid() -> u32 {
    // SAFETY: geteuid no tiene precondiciones.
    unsafe { libc::geteuid() }
}

/// Ruta por defecto: `$XDG_RUNTIME_DIR/inexotty/d.sock` o `/tmp/inexotty-<uid>/d.sock`.
pub fn default_socket() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d).join("inexotty/d.sock"),
        _ => PathBuf::from(format!("/tmp/inexotty-{}/d.sock", euid())),
    }
}

/// El directorio debe ser nuestro, real (no enlace) y sin acceso para grupo ni otros.
fn check_dir(dir: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(dir)?;
    if !m.is_dir() || m.uid() != euid() || m.mode() & 0o077 != 0 {
        return Err(denied("directorio del socket inseguro (dueño o modo)"));
    }
    Ok(())
}

fn secure_dir(dir: &Path) -> io::Result<()> {
    if let Err(e) = check_dir(dir) {
        if e.kind() != io::ErrorKind::NotFound {
            return Err(e);
        }
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        check_dir(dir)?; // otro proceso pudo crearlo antes con otro dueño
    }
    Ok(())
}

pub struct Listener {
    inner: UnixListener,
    path: PathBuf,
}

/// Abre el socket (modo 0600 en directorio 0700). Si quedó uno huérfano de una caída
/// anterior (nadie escucha) lo reemplaza; si hay un daemon vivo devuelve `AddrInUse`.
pub fn listen(path: &Path) -> io::Result<Listener> {
    let dir = path.parent().ok_or_else(|| denied("ruta sin directorio"))?;
    secure_dir(dir)?;
    match fs::symlink_metadata(path) {
        Ok(m) => {
            if !m.file_type().is_socket() || m.uid() != euid() {
                return Err(denied("la ruta existe y no es un socket propio"));
            }
            match UnixStream::connect(path) {
                Ok(_) => return Err(io::ErrorKind::AddrInUse.into()),
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(path)?,
                Err(e) => return Err(e),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let inner = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(Listener { inner, path: path.to_owned() })
}

/// Conexión del cliente, tras comprobar que el socket es nuestro y su directorio seguro.
pub fn connect(path: &Path) -> io::Result<UnixStream> {
    if let Some(dir) = path.parent() {
        check_dir(dir)?;
    }
    UnixStream::connect(path)
}

/// UID del proceso al otro lado.
pub fn peer_uid(s: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: cred y len son válidos para la llamada.
        let r = unsafe {
            libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len)
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(cred.uid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: punteros válidos; el descriptor es un socket Unix.
        if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(uid)
    }
}

/// Acepta solo si el par es `expected`; si no, error `PermissionDenied`.
pub fn authorize(s: &UnixStream, expected: u32) -> io::Result<()> {
    if peer_uid(s)? == expected { Ok(()) } else { Err(denied("par con otro usuario")) }
}

impl Listener {
    /// Siguiente conexión autorizada; las de otros usuarios se cierran y se ignoran.
    pub fn accept(&self) -> io::Result<UnixStream> {
        loop {
            let (s, _) = self.inner.accept()?;
            if authorize(&s, euid()).is_ok() {
                return Ok(s);
            }
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn write_frame<T: Serialize>(w: &mut impl Write, v: &T) -> io::Result<()> {
    let body = serde_json::to_vec(v).map_err(io::Error::other)?;
    if body.len() > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "mensaje demasiado grande"));
    }
    let mut buf = (body.len() as u32).to_be_bytes().to_vec();
    buf.extend(body);
    w.write_all(&buf)?; // una sola escritura: los mensajes no se mezclan
    w.flush()
}

/// `Ok(None)` si el par cerró limpiamente entre mensajes.
pub fn read_frame<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<Option<T>> {
    let mut head = [0u8; 4];
    match r.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_be_bytes(head) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "mensaje demasiado grande"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    serde_json::from_slice(&body).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tty-ipc-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn socket_0600_in_dir_0700() {
        let d = tmp("modes");
        let l = listen(&d.join("s.sock")).unwrap();
        assert_eq!(fs::metadata(&d).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(l.path()).unwrap().mode() & 0o777, 0o600);
        drop(l);
        assert!(!d.join("s.sock").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rejects_open_dir_symlink_and_foreign_file() {
        let d = tmp("deny");
        fs::create_dir_all(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(listen(&d.join("s")).err().unwrap().kind(), io::ErrorKind::PermissionDenied);
        assert!(connect(&d.join("s")).is_err());
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(d.join("f"), b"x").unwrap();
        assert_eq!(listen(&d.join("f")).err().unwrap().kind(), io::ErrorKind::PermissionDenied);
        let link = tmp("link");
        std::os::unix::fs::symlink(&d, &link).unwrap();
        assert_eq!(listen(&link.join("s")).err().unwrap().kind(), io::ErrorKind::PermissionDenied);
        fs::remove_file(link).unwrap();
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn stale_socket_replaced_live_one_refused() {
        let d = tmp("stale");
        let p = d.join("s.sock");
        let l = listen(&p).unwrap();
        assert_eq!(listen(&p).err().unwrap().kind(), io::ErrorKind::AddrInUse);
        drop(l);
        // Caída simulada: socket sin nadie escuchando y el archivo sigue ahí.
        drop(UnixListener::bind(&p).unwrap());
        assert!(p.exists());
        drop(listen(&p).unwrap());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn peer_of_other_uid_is_denied() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_uid(&a).unwrap(), euid());
        assert!(authorize(&a, euid()).is_ok());
        assert_eq!(authorize(&a, euid().wrapping_add(1)).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn frames_roundtrip_and_reject_oversize_or_garbage() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &vec![1u8, 2, 3]).unwrap();
        assert_eq!(read_frame::<Vec<u8>>(&mut &buf[..]).unwrap(), Some(vec![1, 2, 3]));
        assert_eq!(read_frame::<Vec<u8>>(&mut &[][..]).unwrap(), None);
        let huge = ((MAX_FRAME + 1) as u32).to_be_bytes();
        assert_eq!(read_frame::<u8>(&mut &huge[..]).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let mut bad = 3u32.to_be_bytes().to_vec();
        bad.extend(b"{{{");
        assert_eq!(read_frame::<u8>(&mut &bad[..]).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let trunc = [0, 0, 0, 9, b'1'];
        assert!(read_frame::<u8>(&mut &trunc[..]).is_err());
    }
}
