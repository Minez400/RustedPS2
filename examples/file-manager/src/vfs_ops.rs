//! Unified zero-alloc VFS facade over PS2 `mc0:`/`mc1:`, `hdd0:`/`pfs0:` (`FILEXIO`), `mass:`, `host:`, and `cdrom0:`/`cdfs:`.

#[cfg(target_arch = "mips")]
use ps2::fs::{
    fio_dclose, fio_dopen, fio_dread, fxio_dclose, fxio_dopen, fxio_dread, fxio_is_bound,
    IoDirent, IoxDirent,
};
use ps2::fs::{HddStatus, UsbMassStatus};
use ps2::mc::{McCardInfo, McDirEntry, McType};

pub use crate::vfs_helpers::{
    fmt_into, join_rel, set_status_buf, sort_entries, try_read_save_title, Align64, DeviceKind,
    FileItem, SortMode, DEVICES,
};
pub use crate::vfs_rw::{make_dir, remove_entry, VfsReader, VfsWriter};

pub const MAX_ENTRIES: usize = 96;
pub const DMA_CHUNK_BYTES: usize = 4096;

#[repr(C, align(16))]
struct AlignedCoreIrx<const N: usize>([u8; N]);

static RPS2_CORE_IRX: AlignedCoreIrx<{ include_bytes!("../../../toolchains/irx/native/rps2-core.irx").len() }> =
    AlignedCoreIrx(*include_bytes!("../../../toolchains/irx/native/rps2-core.irx"));

/// Loads RustedPS2's native pure-Rust `rps2-core.irx` and queries live IOP RAM telemetry.
pub fn init_native_iop_core() -> Option<ps2::raw::io::iop_bridge::CoreInfoReply> {
    #[cfg(target_arch = "mips")]
    {
        if ps2::system::System::load_irx_buffer(&RPS2_CORE_IRX.0, "").is_ok() {
            for _ in 0..16 {
                if let Ok(true) = ps2::raw::io::iop_bridge::hw::bind_core_bridge() {
                    return ps2::raw::io::iop_bridge::hw::query_core_info().ok();
                }
            }
        }
        None
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = &RPS2_CORE_IRX.0;
        None
    }
}

pub fn mount_usb_mass() -> UsbMassStatus {
    let bundle = ps2::embed_usb_irx!("irx");
    ps2::fs::Fs::mount_mass_with(&bundle)
}

pub fn mount_hdd_driver() -> HddStatus {
    let bundle = ps2::embed_hdd_irx!("irx");
    ps2::fs::Fs::mount_hdd_with(&bundle)
}

pub fn format_hdd_apa() -> Result<(), &'static str> {
    let bundle = ps2::embed_hdd_irx!("irx");
    ps2::fs::Fs::format_hdd_apa_with(&bundle)
        .map_err(|_| "Falha ao formatar HD em APA (verifique DEV9/HDD).")
}

pub fn mount_cdfs_driver() -> bool {
    let bundle = ps2::embed_hdd_irx!("irx");
    ps2::fs::Fs::mount_cdfs_with(&bundle)
}

pub fn format_mc_slot(port: usize) -> Result<(), &'static str> {
    let mc = match port {
        0 => ps2::mc::McPort::SLOT0,
        1 => ps2::mc::McPort::SLOT1,
        _ => return Err("Slot invalido"),
    };
    mc.format().map_err(|_| "Falha ao formatar Memory Card.")
}

pub fn scan_directory(
    dev: DeviceKind,
    rel_path: &str,
    entries: &mut [FileItem; MAX_ENTRIES],
    status_out: &mut [u8; 96],
    status_len: &mut usize,
) -> (usize, Option<McCardInfo>, UsbMassStatus, HddStatus) {
    let mut count = 0usize;
    let mut mc_info = None;
    let mut usb_status = ps2::fs::Fs::mass_status();
    let mut hdd_status = ps2::fs::Fs::hdd_status();

    if !rel_path.is_empty() {
        entries[0] = FileItem::from_name("..", 0, true, true, 0, [0; 3]);
        count = 1;
    }

    if let Some(mc) = dev.mc_port() {
        if let Err(err) = mc.init() {
            set_status_buf(status_out, status_len, format_args!("MC erro: {:?}", err));
            return (count, None, usb_status, hdd_status);
        }
        if let Ok(info) = mc.info() {
            mc_info = Some(info);
            if info.card_type == McType::NoCard {
                set_status_buf(status_out, status_len, format_args!("Slot sem Memory Card."));
                return (count, mc_info, usb_status, hdd_status);
            }
            if !info.formatted {
                set_status_buf(status_out, status_len, format_args!("MC nao formatado (use MISC)."));
                return (count, mc_info, usb_status, hdd_status);
            }
        }
        let mut pat_buf = [0u8; 192];
        let pat = if rel_path.is_empty() {
            "/*"
        } else {
            fmt_into(&mut pat_buf, format_args!("/{}/*", rel_path))
        };
        let mut raw = [McDirEntry::default(); 64];
        match mc.list_dir(pat, &mut raw) {
            Ok(n) => {
                for e in raw.iter().take(n) {
                    if count >= MAX_ENTRIES {
                        break;
                    }
                    let nm = e.name_str();
                    if !nm.is_empty() && nm != "." && nm != ".." {
                        entries[count] = FileItem::from_name(
                            nm,
                            e.file_size_bytes,
                            e.is_dir(),
                            false,
                            e.attr_file,
                            [e.modified.year, e.modified.month as u16, e.modified.day as u16],
                        );
                        count += 1;
                    }
                }
                let real = count.saturating_sub(usize::from(!rel_path.is_empty()));
                set_status_buf(status_out, status_len, format_args!("{} itens carregados.", real));
            }
            Err(err) => {
                set_status_buf(status_out, status_len, format_args!("MC dir erro: {:?}", err));
            }
        }
        return (count, mc_info, usb_status, hdd_status);
    }

    if matches!(dev, DeviceKind::Mass) {
        usb_status = mount_usb_mass();
    } else if matches!(dev, DeviceKind::Hdd0 | DeviceKind::Pfs0) {
        hdd_status = mount_hdd_driver();
    } else if matches!(dev, DeviceKind::Cdrom) {
        let _ = mount_cdfs_driver();
    }

    #[cfg(target_arch = "mips")]
    {
        if matches!(dev, DeviceKind::Hdd0) {
            scan_hdd_partitions(entries, &mut count, hdd_status, status_out, status_len);
            return (count, mc_info, usb_status, hdd_status);
        }

        let mut dir_buf = [0u8; 240];
        let dir_path = match format_dir_target(dev, rel_path, &mut dir_buf) {
            Ok(p) => p,
            Err(_) => {
                set_status_buf(status_out, status_len, format_args!("Caminho muito longo."));
                return (count, mc_info, usb_status, hdd_status);
            }
        };

        let listed = if matches!(dev, DeviceKind::Pfs0) && fxio_is_bound() {
            scan_fxio_dir(dir_path, entries, &mut count)
        } else {
            let ok = scan_fio_dir(dir_path, entries, &mut count);
            if ok.is_err() && matches!(dev, DeviceKind::Mass) && rel_path.is_empty() {
                scan_fio_dir("mass0:/", entries, &mut count)
            } else {
                ok
            }
        };

        match listed {
            Ok(()) => {
                let real = count.saturating_sub(usize::from(!rel_path.is_empty()));
                set_status_buf(
                    status_out,
                    status_len,
                    format_args!("{} itens em {}", real, dir_path),
                );
            }
            Err(()) => {
                if matches!(dev, DeviceKind::Mass) && usb_status == UsbMassStatus::DriversMissing {
                    set_status_buf(status_out, status_len, format_args!("USB sem IRX (veja irx/README.md)."));
                } else if matches!(dev, DeviceKind::Mass) {
                    set_status_buf(status_out, status_len, format_args!("Pendrive nao detectado em mass:/."));
                } else if matches!(dev, DeviceKind::Pfs0) {
                    set_status_buf(status_out, status_len, format_args!("Nenhuma particao montada em pfs0:/."));
                } else {
                    set_status_buf(status_out, status_len, format_args!("{} indisponivel.", dev.prefix()));
                }
            }
        }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (entries, rel_path);
        set_status_buf(status_out, status_len, format_args!("Host preview (somente PS2)."));
    }

    (count, mc_info, usb_status, hdd_status)
}

#[cfg(target_arch = "mips")]
pub(crate) fn format_dir_target<'a>(dev: DeviceKind, rel: &str, buf: &'a mut [u8; 240]) -> Result<&'a str, ()> {
    if matches!(dev, DeviceKind::Cdrom) {
        if mount_cdfs_driver() {
            return ps2::fs::format_ps2_path(ps2::fs::MountPoint::Cdfs, rel, buf).map_err(|_| ());
        }
        // Optical disc directory paths for `fio_dopen` must not have the `;1` file version suffix.
        let p = ps2::fs::format_ps2_path(ps2::fs::MountPoint::Cdrom0, rel, buf).map_err(|_| ())?;
        return Ok(p.strip_suffix(";1").unwrap_or(p));
    }
    ps2::fs::format_ps2_path(dev.mount_point(), rel, buf).map_err(|_| ())
}

#[cfg(target_arch = "mips")]
pub(crate) fn format_file_target<'a>(dev: DeviceKind, rel: &str, buf: &'a mut [u8; 240]) -> Result<&'a str, ()> {
    if matches!(dev, DeviceKind::Cdrom) {
        if mount_cdfs_driver() {
            return ps2::fs::format_ps2_path(ps2::fs::MountPoint::Cdfs, rel, buf).map_err(|_| ());
        }
        // Preserve ISO-9660 `;1` version suffix required by ROM `cdrom0:` `fio_open`.
        return ps2::fs::format_ps2_path(ps2::fs::MountPoint::Cdrom0, rel, buf).map_err(|_| ());
    }
    ps2::fs::format_ps2_path(dev.mount_point(), rel, buf).map_err(|_| ())
}

#[cfg(target_arch = "mips")]
fn scan_fio_dir(dir_path: &str, entries: &mut [FileItem; MAX_ENTRIES], count: &mut usize) -> Result<(), ()> {
    let dfd = fio_dopen(dir_path).map_err(|_| ())?;
    let mut ent = IoDirent::zeroed();
    while *count < MAX_ENTRIES {
        match fio_dread(dfd, &mut ent) {
            Ok(true) => {
                let nm = ent.name_str();
                if !nm.is_empty() && nm != "." && nm != ".." {
                    entries[*count] = FileItem::from_name(
                        nm,
                        ent.stat.size,
                        ent.stat.is_dir(),
                        false,
                        ent.stat.attr as u16,
                        [0; 3],
                    );
                    *count += 1;
                }
            }
            _ => break,
        }
    }
    let _ = fio_dclose(dfd);
    Ok(())
}

#[cfg(target_arch = "mips")]
fn scan_fxio_dir(dir_path: &str, entries: &mut [FileItem; MAX_ENTRIES], count: &mut usize) -> Result<(), ()> {
    let dfd = fxio_dopen(dir_path).map_err(|_| ())?;
    let mut ent = IoxDirent::zeroed();
    while *count < MAX_ENTRIES {
        match fxio_dread(dfd, &mut ent) {
            Ok(true) => {
                let nm = ent.name_str();
                if !nm.is_empty() && nm != "." && nm != ".." {
                    entries[*count] = FileItem::from_name(
                        nm,
                        ent.stat.size,
                        ent.stat.is_dir(),
                        false,
                        ent.stat.attr as u16,
                        [0; 3],
                    );
                    *count += 1;
                }
            }
            _ => break,
        }
    }
    let _ = fxio_dclose(dfd);
    Ok(())
}

#[cfg(target_arch = "mips")]
fn scan_hdd_partitions(
    entries: &mut [FileItem; MAX_ENTRIES],
    count: &mut usize,
    hdd_status: HddStatus,
    status_out: &mut [u8; 96],
    status_len: &mut usize,
) {
    if hdd_status == HddStatus::DriversMissing {
        set_status_buf(status_out, status_len, format_args!("HDD sem IRX (ps2dev9/atad/hdd/fs/fileXio)."));
        return;
    }
    if hdd_status == HddStatus::Unformatted {
        set_status_buf(
            status_out,
            status_len,
            format_args!("HD nao formatado em APA (use MISC -> Formatar HD)."),
        );
        return;
    }
    if let Ok(dfd) = fxio_dopen("hdd0:") {
        let mut ent = IoxDirent::zeroed();
        while *count < MAX_ENTRIES {
            match fxio_dread(dfd, &mut ent) {
                Ok(true) => {
                    let nm = ent.name_str();
                    if !nm.is_empty() && !nm.starts_with("__empty") {
                        // Mark APA partitions as enterable (`is_dir = true`, attr flag `0x4000`).
                        let size_bytes = ent.stat.size.saturating_mul(512);
                        entries[*count] = FileItem::from_name(nm, size_bytes, true, false, 0x4000, [0; 3]);
                        *count += 1;
                    }
                }
                _ => break,
            }
        }
        let _ = fxio_dclose(dfd);
        set_status_buf(
            status_out,
            status_len,
            format_args!("{} particoes HDD (aperte [X] para montar pfs0:)", *count),
        );
    } else {
        set_status_buf(status_out, status_len, format_args!("HD interno PS2 nao detectado."));
    }
}
