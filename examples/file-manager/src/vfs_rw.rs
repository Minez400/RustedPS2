//! VFS file reader/writer, directory creation, and deletion across MC, FILEIO, and FILEXIO.

#[cfg(target_arch = "mips")]
use ps2::fs::{
    fxio_is_bound, fxio_mkdir, fxio_path_op, FileHandle, FileXioFn, Fs, FxioFileHandle, OpenFlags,
    SeekFrom, VfsReadSeek,
};
#[cfg(target_arch = "mips")]
use ps2::mc::{McPort, McSaveFile, OpenFlags as McOpenFlags};

use crate::vfs_helpers::{fmt_into, DeviceKind};
#[cfg(target_arch = "mips")]
use crate::vfs_ops::format_file_target;

pub enum VfsReader {
    #[cfg(target_arch = "mips")]
    Mc(McSaveFile),
    #[cfg(target_arch = "mips")]
    Fio(FileHandle),
    #[cfg(target_arch = "mips")]
    Fxio(FxioFileHandle),
    #[cfg(not(target_arch = "mips"))]
    Stub,
}

impl VfsReader {
    pub fn open(dev: DeviceKind, rel_path: &str) -> Result<Self, &'static str> {
        #[cfg(target_arch = "mips")]
        {
            if let Some(mc) = dev.mc_port() {
                let mut p_buf = [0u8; 224];
                let p = fmt_into(&mut p_buf, format_args!("/{}", rel_path));
                mc.open(p, McOpenFlags::RDONLY)
                    .map(Self::Mc)
                    .map_err(|_| "Erro abrindo arquivo MC")
            } else {
                let mut p_buf = [0u8; 240];
                let p = format_file_target(dev, rel_path, &mut p_buf).map_err(|_| "Caminho longo")?;
                if matches!(dev, DeviceKind::Pfs0) && fxio_is_bound() {
                    FxioFileHandle::open(p, OpenFlags::RDONLY)
                        .map(Self::Fxio)
                        .map_err(|_| "Erro abrindo pfs0:")
                } else {
                    Fs::open(p, OpenFlags::RDONLY)
                        .map(Self::Fio)
                        .map_err(|_| "Erro abrindo origem")
                }
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (dev, rel_path);
            Err("Indisponivel fora do PS2")
        }
    }

    pub fn read_chunk(&mut self, dst: &mut [u8]) -> Result<usize, &'static str> {
        match self {
            #[cfg(target_arch = "mips")]
            Self::Mc(f) => f.read(dst).map_err(|_| "Erro lendo MC"),
            #[cfg(target_arch = "mips")]
            Self::Fio(f) => f.read(dst).map_err(|_| "Erro lendo arquivo"),
            #[cfg(target_arch = "mips")]
            Self::Fxio(f) => f.read(dst).map_err(|_| "Erro lendo PFS"),
            #[cfg(not(target_arch = "mips"))]
            Self::Stub => {
                let _ = dst;
                Ok(0)
            }
        }
    }

    pub fn open_external(full_path: &str) -> Result<(Option<DeviceKind>, Self), &'static str> {
        let p = full_path.trim();
        if p.is_empty() {
            return Err("Caminho vazio");
        }
        #[cfg(target_arch = "mips")]
        {
            if let Some(sub) = strip_prefix_ci(p, "mc0:") {
                let mut norm = [0u8; 224];
                let mc_p = normalize_mc_sub(sub, &mut norm);
                return McPort::SLOT0
                    .open(mc_p, McOpenFlags::RDONLY)
                    .map(|f| (Some(DeviceKind::Mc0), Self::Mc(f)))
                    .map_err(|_| "Arquivo nao encontrado em mc0:");
            }
            if let Some(sub) = strip_prefix_ci(p, "mc1:") {
                let mut norm = [0u8; 224];
                let mc_p = normalize_mc_sub(sub, &mut norm);
                return McPort::SLOT1
                    .open(mc_p, McOpenFlags::RDONLY)
                    .map(|f| (Some(DeviceKind::Mc1), Self::Mc(f)))
                    .map_err(|_| "Arquivo nao encontrado em mc1:");
            }
            if strip_prefix_ci(p, "pfs0:").is_some() && fxio_is_bound() {
                return FxioFileHandle::open(p, OpenFlags::RDONLY)
                    .map(|f| (Some(DeviceKind::Pfs0), Self::Fxio(f)))
                    .map_err(|_| "Erro abrindo pfs0:");
            }
            if let Ok(f) = Fs::open(p, OpenFlags::RDONLY) {
                return Ok((detect_external_dev(p), Self::Fio(f)));
            }
            if let Some(rest) = strip_prefix_ci(p, "host:") {
                let mut alt = [0u8; 240];
                let alt_p = fmt_into(&mut alt, format_args!("host0:{}", rest));
                if let Ok(f) = Fs::open(alt_p, OpenFlags::RDONLY) {
                    return Ok((Some(DeviceKind::Host), Self::Fio(f)));
                }
            } else if let Some(rest) = strip_prefix_ci(p, "host0:") {
                let mut alt = [0u8; 240];
                let alt_p = fmt_into(&mut alt, format_args!("host:{}", rest));
                if let Ok(f) = Fs::open(alt_p, OpenFlags::RDONLY) {
                    return Ok((Some(DeviceKind::Host), Self::Fio(f)));
                }
            }
            Err("Nao encontrado (verifique HostFS/caminho)")
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = p;
            Err("Indisponivel fora do PS2")
        }
    }

    pub fn seek(&mut self, pos: ps2::fs::SeekFrom) -> Result<u64, &'static str> {
        match self {
            #[cfg(target_arch = "mips")]
            Self::Mc(f) => f.seek(pos).map(|p| p as u64).map_err(|_| "Erro seek MC"),
            #[cfg(target_arch = "mips")]
            Self::Fio(f) => f.seek(pos).map_err(|_| "Erro seek arquivo"),
            #[cfg(target_arch = "mips")]
            Self::Fxio(f) => f.seek(pos).map(|p| p as u64).map_err(|_| "Erro seek PFS"),
            #[cfg(not(target_arch = "mips"))]
            Self::Stub => {
                let _ = pos;
                Ok(0)
            }
        }
    }

    pub fn measure_len(&mut self) -> Result<u64, &'static str> {
        #[cfg(target_arch = "mips")]
        {
            let end = self.seek(SeekFrom::End(0))?;
            let _ = self.seek(SeekFrom::Set(0));
            Ok(end)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            Ok(0)
        }
    }
}

pub enum VfsWriter {
    #[cfg(target_arch = "mips")]
    Mc(McSaveFile),
    #[cfg(target_arch = "mips")]
    Fio(FileHandle),
    #[cfg(target_arch = "mips")]
    Fxio(FxioFileHandle),
    #[cfg(not(target_arch = "mips"))]
    Stub,
}

impl VfsWriter {
    pub fn create(dev: DeviceKind, rel_path: &str) -> Result<Self, &'static str> {
        if !dev.can_write() {
            return Err("Dispositivo somente leitura");
        }
        #[cfg(target_arch = "mips")]
        {
            if let Some(mc) = dev.mc_port() {
                let mut p_buf = [0u8; 224];
                let p = fmt_into(&mut p_buf, format_args!("/{}", rel_path));
                let flags = McOpenFlags::WRONLY.or(McOpenFlags::CREAT).or(McOpenFlags::TRUNC);
                mc.open(p, flags).map(Self::Mc).map_err(|_| "Erro criando no MC")
            } else {
                let mut p_buf = [0u8; 240];
                let p = ps2::fs::format_ps2_path(dev.mount_point(), rel_path, &mut p_buf)
                    .map_err(|_| "Caminho longo")?;
                let flags = OpenFlags::WRONLY.or(OpenFlags::CREAT).or(OpenFlags::TRUNC);
                if matches!(dev, DeviceKind::Pfs0) && fxio_is_bound() {
                    FxioFileHandle::open(p, flags)
                        .map(Self::Fxio)
                        .map_err(|_| "Erro criando em pfs0:")
                } else {
                    Fs::open(p, flags).map(Self::Fio).map_err(|_| "Erro criando arquivo")
                }
            }
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = (dev, rel_path);
            Err("Indisponivel fora do PS2")
        }
    }

    pub fn write_all(&mut self, src: &[u8]) -> Result<(), &'static str> {
        match self {
            #[cfg(target_arch = "mips")]
            Self::Mc(f) => f.write_all(src).map(|_| ()).map_err(|_| "Erro escrevendo MC"),
            #[cfg(target_arch = "mips")]
            Self::Fio(f) => write_all_stream(|b| f.write(b).map_err(|_| "Erro escrevendo destino"), src),
            #[cfg(target_arch = "mips")]
            Self::Fxio(f) => write_all_stream(|b| f.write(b).map_err(|_| "Erro escrevendo PFS"), src),
            #[cfg(not(target_arch = "mips"))]
            Self::Stub => {
                let _ = src;
                Ok(())
            }
        }
    }

    pub fn create_external(full_path: &str) -> Result<Self, &'static str> {
        let p = full_path.trim();
        if strip_prefix_ci(p, "cdrom0:").is_some()
            || strip_prefix_ci(p, "cdfs:").is_some()
            || strip_prefix_ci(p, "hdd0:").is_some()
        {
            return Err("Dispositivo somente leitura");
        }
        #[cfg(target_arch = "mips")]
        {
            if let Some(sub) = strip_prefix_ci(p, "mc0:") {
                let mut norm = [0u8; 224];
                let mc_p = normalize_mc_sub(sub, &mut norm);
                let flags = McOpenFlags::WRONLY.or(McOpenFlags::CREAT).or(McOpenFlags::TRUNC);
                return McPort::SLOT0
                    .open(mc_p, flags)
                    .map(Self::Mc)
                    .map_err(|_| "Erro salvando em mc0:");
            }
            if let Some(sub) = strip_prefix_ci(p, "mc1:") {
                let mut norm = [0u8; 224];
                let mc_p = normalize_mc_sub(sub, &mut norm);
                let flags = McOpenFlags::WRONLY.or(McOpenFlags::CREAT).or(McOpenFlags::TRUNC);
                return McPort::SLOT1
                    .open(mc_p, flags)
                    .map(Self::Mc)
                    .map_err(|_| "Erro salvando em mc1:");
            }
            let flags = OpenFlags::WRONLY.or(OpenFlags::CREAT).or(OpenFlags::TRUNC);
            if strip_prefix_ci(p, "pfs0:").is_some() && fxio_is_bound() {
                return FxioFileHandle::open(p, flags)
                    .map(Self::Fxio)
                    .map_err(|_| "Erro salvando em pfs0:");
            }
            if let Ok(f) = Fs::open(p, flags) {
                return Ok(Self::Fio(f));
            }
            if let Some(sub) = strip_prefix_ci(p, "host:") {
                let mut alt = [0u8; 240];
                let a = fmt_into(&mut alt, format_args!("host0:{}", sub));
                if let Ok(f) = Fs::open(a, flags) {
                    return Ok(Self::Fio(f));
                }
            } else if let Some(sub) = strip_prefix_ci(p, "host0:") {
                let mut alt = [0u8; 240];
                let a = fmt_into(&mut alt, format_args!("host:{}", sub));
                if let Ok(f) = Fs::open(a, flags) {
                    return Ok(Self::Fio(f));
                }
            }
            Err("Erro salvando arquivo")
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = p;
            Err("Indisponivel fora do PS2")
        }
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    if sb.len() < pb.len() {
        return None;
    }
    if sb[..pb.len()].eq_ignore_ascii_case(pb) {
        Some(&s[pb.len()..])
    } else {
        None
    }
}

#[cfg(target_arch = "mips")]
fn normalize_mc_sub<'a>(sub: &str, buf: &'a mut [u8; 224]) -> &'a str {
    let clean = sub.trim_start_matches('/');
    fmt_into(buf, format_args!("/{}", clean))
}

#[cfg(target_arch = "mips")]
fn detect_external_dev(p: &str) -> Option<DeviceKind> {
    if strip_prefix_ci(p, "mc0:").is_some() {
        Some(DeviceKind::Mc0)
    } else if strip_prefix_ci(p, "mc1:").is_some() {
        Some(DeviceKind::Mc1)
    } else if strip_prefix_ci(p, "pfs0:").is_some() {
        Some(DeviceKind::Pfs0)
    } else if strip_prefix_ci(p, "hdd0:").is_some() {
        Some(DeviceKind::Hdd0)
    } else if strip_prefix_ci(p, "mass").is_some() {
        Some(DeviceKind::Mass)
    } else if strip_prefix_ci(p, "cdrom0:").is_some() || strip_prefix_ci(p, "cdfs:").is_some() {
        Some(DeviceKind::Cdrom)
    } else if strip_prefix_ci(p, "host").is_some() {
        Some(DeviceKind::Host)
    } else {
        None
    }
}

#[cfg(target_arch = "mips")]
fn write_all_stream<F: FnMut(&[u8]) -> Result<usize, &'static str>>(
    mut write_fn: F,
    mut rem: &[u8],
) -> Result<(), &'static str> {
    while !rem.is_empty() {
        let n = write_fn(rem)?;
        if n == 0 {
            return Err("Escrita interrompida");
        }
        rem = &rem[n..];
    }
    Ok(())
}

pub fn make_dir(dev: DeviceKind, rel_path: &str) -> Result<(), &'static str> {
    if !dev.can_write() {
        return Err("Dispositivo somente leitura");
    }
    #[cfg(target_arch = "mips")]
    {
        if let Some(mc) = dev.mc_port() {
            let mut p_buf = [0u8; 224];
            let p = fmt_into(&mut p_buf, format_args!("/{}", rel_path));
            match mc.mkdir(p) {
                Ok(()) => Ok(()),
                Err(e) => {
                    let mut pat_buf = [0u8; 232];
                    let pat = fmt_into(&mut pat_buf, format_args!("/{}/*", rel_path));
                    let mut probe = [ps2::mc::McDirEntry::default(); 1];
                    if mc.list_dir(pat, &mut probe).is_ok() {
                        Ok(())
                    } else if matches!(e, ps2::mc::McRpcError::FullDevice) {
                        Err("Memory Card cheio")
                    } else {
                        Err("Erro criando pasta no Memory Card")
                    }
                }
            }
        } else {
            let mut p_buf = [0u8; 240];
            let p = ps2::fs::format_ps2_path(dev.mount_point(), rel_path, &mut p_buf)
                .map_err(|_| "Caminho longo")?;
            if matches!(dev, DeviceKind::Pfs0) && fxio_is_bound() {
                if fxio_mkdir(p, 0o777).is_ok() {
                    return Ok(());
                }
                // Succeed only if the target directory already exists (e.g., recursive folder merge).
                if let Ok(fd) = ps2::raw::io::filexio_hw::fxio_dopen(p) {
                    let _ = ps2::raw::io::filexio_hw::fxio_dclose(fd);
                    return Ok(());
                }
                Err("Erro criando pasta em pfs0:")
            } else {
                if Fs::mkdir(p).is_ok() {
                    return Ok(());
                }
                if let Ok(fd) = ps2::raw::io::fileio::hw::fio_dopen(p) {
                    let _ = ps2::raw::io::fileio::hw::fio_dclose(fd);
                    return Ok(());
                }
                Err("Erro criando pasta")
            }
        }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (dev, rel_path);
        Err("Indisponivel fora do PS2")
    }
}

pub fn remove_entry(dev: DeviceKind, rel_path: &str, is_dir: bool) -> Result<(), &'static str> {
    if !dev.can_write() {
        return Err("Dispositivo somente leitura");
    }
    #[cfg(target_arch = "mips")]
    {
        if let Some(mc) = dev.mc_port() {
            let mut p_buf = [0u8; 224];
            let p = fmt_into(&mut p_buf, format_args!("/{}", rel_path));
            mc.delete(p).map_err(|_| "Falha ao remover do MC")
        } else {
            let mut p_buf = [0u8; 240];
            let p = ps2::fs::format_ps2_path(dev.mount_point(), rel_path, &mut p_buf)
                .map_err(|_| "Caminho longo")?;
            if matches!(dev, DeviceKind::Pfs0) && fxio_is_bound() {
                let op = if is_dir { FileXioFn::Rmdir } else { FileXioFn::Remove };
                fxio_path_op(op, p).map_err(|_| "Falha ao remover em PFS")
            } else if is_dir {
                Fs::rmdir(p).map_err(|_| "Falha ao remover pasta")
            } else {
                Fs::remove(p).map_err(|_| "Falha ao remover arquivo")
            }
        }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (dev, rel_path, is_dir);
        Err("Indisponivel fora do PS2")
    }
}
