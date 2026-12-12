//! Түр (.mda-part) файл: offset ашиглан random-access бичилт, sparse preallocation,
//! sync, эцсийн нэр рүү аюулгүй шилжүүлэх.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct PartFile {
    file: Arc<File>,
    pub path: PathBuf,
}

impl PartFile {
    /// Түр файлыг нээнэ (байхгүй бол үүсгэнэ). `size` мэдэгдэж байвал урьдчилан
    /// тэр хэмжээнд тохируулна (sparse: дискэнд шууд 0 бичихгүй).
    pub fn open(path: &Path, size: Option<u64>, truncate: bool) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(truncate)
            .open(path)?;
        #[cfg(windows)]
        set_sparse(&file);
        if let Some(sz) = size {
            if file.metadata()?.len() != sz {
                file.set_len(sz)?;
            }
        }
        Ok(PartFile {
            file: Arc::new(file),
            path: path.to_path_buf(),
        })
    }

    pub fn write_all_at(&self, mut offset: u64, mut buf: &[u8]) -> io::Result<()> {
        while !buf.is_empty() {
            let n = write_at(&self.file, buf, offset)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "write returned 0"));
            }
            buf = &buf[n..];
            offset += n as u64;
        }
        Ok(())
    }

    pub fn read_exact_at(&self, mut offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
        while !buf.is_empty() {
            let n = read_at(&self.file, buf, offset)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "unexpected EOF"));
            }
            let tmp = buf;
            buf = &mut tmp[n..];
            offset += n as u64;
        }
        Ok(())
    }

    pub fn sync(&self) -> io::Result<()> {
        self.file.sync_data()
    }

    pub fn len(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }

    pub fn set_len(&self, len: u64) -> io::Result<()> {
        self.file.set_len(len)
    }
}

#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(f, buf, off)
}
#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, buf, off)
}
#[cfg(windows)]
fn write_at(f: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(f, buf, off)
}
#[cfg(windows)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, buf, off)
}

/// NTFS дээр файлыг sparse болгоно: том файлын төгсгөл рүү бичихэд Windows
/// өмнөх бүх хэсгийг 0-ээр дүүргэж хүлээлгэхгүй.
#[cfg(windows)]
fn set_sparse(file: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let mut returned: u32 = 0;
    // Алдаа гарвал (FAT32 г.м.) энгийн файлаар үргэлжилнэ.
    unsafe {
        DeviceIoControl(
            file.as_raw_handle() as _,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        );
    }
}

/// Хавтас дотор давхцахгүй нэр олно: `file.zip`, `file (1).zip`, `file (2).zip` ...
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", mda_common::TaskId::new()))
}

/// `path` нь `dir` дотор байгаа эсэхийг шалгана (path traversal хамгаалалт).
pub fn is_inside(dir: &Path, path: &Path) -> bool {
    match (dir.canonicalize(), path.parent().and_then(|p| p.canonicalize().ok())) {
        (Ok(d), Some(p)) => p.starts_with(d),
        _ => false,
    }
}

/// Түр файлыг эцсийн нэр рүү шилжүүлнэ. Эцсийн нэр давхцвал шинэ нэр сонгоно.
pub fn finalize(part: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    let target = unique_path(dir, name);
    std::fs::rename(part, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_access_and_unique() {
        let dir = std::env::temp_dir().join(format!("mda-file-{}", mda_common::TaskId::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.mda-part");
        let f = PartFile::open(&p, Some(10), true).unwrap();
        f.write_all_at(5, b"world").unwrap();
        f.write_all_at(0, b"hello").unwrap();
        let mut buf = [0u8; 10];
        f.read_exact_at(0, &mut buf).unwrap();
        assert_eq!(&buf, b"helloworld");
        drop(f);
        std::fs::write(dir.join("a.txt"), b"1").unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("a (1).txt"));
        let out = finalize(&p, &dir, "a.txt").unwrap();
        assert_eq!(out, dir.join("a (1).txt"));
        assert_eq!(std::fs::read(&out).unwrap(), b"helloworld");
        assert!(is_inside(&dir, &out));
        assert!(!is_inside(&dir, Path::new("/etc/passwd")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
