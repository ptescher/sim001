//! The serial line between a radio and a flight computer: a real one's USB device, or a TCP
//! connection that stands in for it.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// One end of a serial line.
pub enum Line {
    Tcp(TcpStream),
    #[cfg(unix)]
    Device(std::fs::File),
}

impl Read for Line {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Line::Tcp(s) => s.read(buf),
            #[cfg(unix)]
            Line::Device(f) => f.read(buf),
        }
    }
}

impl Write for Line {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Line::Tcp(s) => s.write(buf),
            #[cfg(unix)]
            Line::Device(f) => f.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Line::Tcp(s) => s.flush(),
            #[cfg(unix)]
            Line::Device(f) => f.flush(),
        }
    }
}

/// CRSF runs at 420 000 baud.
pub const BAUD: u32 = 420_000;

/// The line in raw mode (no echo, no line editing, no CR/NL translation: CRSF is binary) and
/// non-blocking, as the loop that reads it expects. On macOS the speed is set too; elsewhere the
/// device keeps the speed it has (a pseudo-terminal has none).
#[cfg(unix)]
pub fn open_device(path: &str) -> std::io::Result<Line> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open(path)?;
    let fd = f.as_raw_fd();
    // SAFETY: fd is open; termios is plain data.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        libc::cfmakeraw(&mut t);
        t.c_cflag |= libc::CLOCAL | libc::CREAD;
        t.c_cc[libc::VMIN] = 0;
        t.c_cc[libc::VTIME] = 0;
        if libc::tcsetattr(fd, libc::TCSANOW, &t) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(target_os = "macos")]
    // SAFETY: fd is open; IOSSIOSPEED takes a pointer to a speed_t.
    unsafe {
        const IOSSIOSPEED: libc::c_ulong = 0x8004_5402;
        let speed: libc::speed_t = BAUD as libc::speed_t;
        // A pseudo-terminal has no speed to set: ignore the failure.
        let _ = libc::ioctl(fd, IOSSIOSPEED, &speed);
    }
    Ok(Line::Device(f))
}

#[cfg(not(unix))]
pub fn open_device(path: &str) -> std::io::Result<Line> {
    Err(std::io::Error::new(ErrorKind::Unsupported, format!("serial devices ({path}) need a Unix system")))
}

pub fn nonblocking(l: Line) -> Line {
    if let Line::Tcp(s) = &l {
        let _ = (s.set_nonblocking(true), s.set_nodelay(true));
    }
    l
}

/// Reads what is waiting; `Ok(None)` is a line that has hung up.
pub fn read_some(l: &mut Line, buf: &mut [u8]) -> Option<usize> {
    match l.read(buf) {
        Ok(0) if matches!(l, Line::Tcp(_)) => None,
        Ok(n) => Some(n),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::TimedOut) => Some(0),
        Err(_) => None,
    }
}

pub fn write_all(l: &mut Line, mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        match l.write(bytes) {
            Ok(0) => return false,
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(1)),
            Err(_) => return false,
        }
    }
    true
}
