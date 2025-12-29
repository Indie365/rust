use crate::ffi::OsStr;
use crate::path::Path;
#[cfg(not(doc))]
use crate::sys::c::{AF_UNIX, SOCKADDR, SOCKADDR_UN};
use crate::sys::cvt_nz;
use crate::{fmt, io, mem};

#[cfg(not(doc))]
pub fn sockaddr_un(path: &Path) -> io::Result<(SOCKADDR_UN, usize)> {
    // path to UTF-8 bytes
    let bytes = path
        .to_str()
        .ok_or(io::Error::new(io::ErrorKind::InvalidInput, "path must be valid UTF-8"))?
        .as_bytes();
    if bytes.contains(&b'\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path must not contain interior null bytes",
        ));
    }
    if bytes.len() > 107 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "path too long"));
    }
    let mut addr = SOCKADDR_UN { sun_family: AF_UNIX, sun_path: [0; 108] };
    for (i, &byte) in bytes.iter().enumerate() {
        addr.sun_path[i] = byte as i8;
    }
    let len = SUN_PATH_OFFSET + bytes.len() + 1;
    Ok((addr, len))
}
#[cfg(not(doc))]
const SUN_PATH_OFFSET: usize = mem::offset_of!(SOCKADDR_UN, sun_path);
pub struct SocketAddr {
    #[cfg(not(doc))]
    pub(super) addr: SOCKADDR_UN,
    pub(super) len: u32, // Use u32 here as same as libc::socklen_t
}
impl fmt::Debug for SocketAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.as_pathname().ok_or(fmt::Error)?;
        write!(f, "{path:?} (pathname)")
    }
}
#[cfg(not(doc))]
impl SocketAddr {
    pub(super) fn new<F>(f: F) -> io::Result<SocketAddr>
    where
        F: FnOnce(*mut SOCKADDR, *mut i32) -> i32,
    {
        unsafe {
            let mut addr: SOCKADDR_UN = mem::zeroed();
            let mut len = mem::size_of::<SOCKADDR_UN>() as i32;
            cvt_nz(f(&raw mut addr as *mut _, &mut len))?;
            SocketAddr::from_parts(addr, len)
        }
    }
    pub(super) fn from_parts(addr: SOCKADDR_UN, len: i32) -> io::Result<SocketAddr> {
        if addr.sun_family != AF_UNIX {
            Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid address family"))
        } else if len < SUN_PATH_OFFSET as _ || len > mem::size_of::<SOCKADDR_UN>() as _ {
            Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid address length"))
        } else {
            Ok(SocketAddr { addr, len: len as _ })
        }
    }
    pub fn as_pathname(&self) -> Option<&Path> {
        let path = unsafe {
            let bytes = mem::transmute::<&[i8], &[u8]>(&self.addr.sun_path);
            OsStr::from_encoded_bytes_unchecked(bytes)
        };
        Some(Path::new(path))
    }
    pub fn from_pathname<P>(path: P) -> io::Result<SocketAddr>
    where
        P: AsRef<Path>,
    {
        sockaddr_un(path.as_ref()).map(|(addr, len)| SocketAddr { addr, len: len as _ })
    }
}
