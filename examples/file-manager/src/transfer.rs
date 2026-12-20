//! Non-blocking recursive Copy / Move / Rename / Delete engine (`16 KB/frame`, `Align64` DMA buffer).

use crate::clipboard::{is_subpath_of, DfsNode, StepTask};
pub use crate::clipboard::{
    ClipboardSet, JobTickResult, TransferMode, MAX_DIR_DEPTH, MAX_JOB_STEPS,
};
use crate::vfs_ops::{
    fmt_into, join_rel, make_dir, remove_entry, scan_directory, Align64, DeviceKind, FileItem,
    VfsReader, VfsWriter, DMA_CHUNK_BYTES, MAX_ENTRIES,
};

const CHUNKS_PER_FRAME: usize = 4; // 4 * 4096 B = 16 KB/frame -> smooth 60 FPS progress UI

pub struct TransferJob {
    pub active: bool,
    pub mode: TransferMode,
    pub clear_clipboard: bool,
    pub src_dev: DeviceKind,
    pub dst_dev: DeviceKind,
    tasks: [StepTask; MAX_JOB_STEPS],
    cleanup: [StepTask; MAX_JOB_STEPS],
    task_count: usize,
    task_idx: usize,
    pub items_done: usize,
    pub items_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_name: [u8; 48],
    pub current_len: u8,
    reader: Option<VfsReader>,
    writer: Option<VfsWriter>,
    pub dma_buf: Align64<[u8; DMA_CHUNK_BYTES]>,
    scan_scratch: [FileItem; MAX_ENTRIES],
    dfs_stack: [DfsNode; 32],
}

impl TransferJob {
    pub const fn new() -> Self {
        Self {
            active: false,
            mode: TransferMode::Copy,
            clear_clipboard: false,
            src_dev: DeviceKind::Mc0,
            dst_dev: DeviceKind::Mc0,
            tasks: [StepTask::EMPTY; MAX_JOB_STEPS],
            cleanup: [StepTask::EMPTY; MAX_JOB_STEPS],
            task_count: 0,
            task_idx: 0,
            items_done: 0,
            items_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            current_name: [0; 48],
            current_len: 0,
            reader: None,
            writer: None,
            dma_buf: Align64([0; DMA_CHUNK_BYTES]),
            scan_scratch: [FileItem::EMPTY; MAX_ENTRIES],
            dfs_stack: [DfsNode::EMPTY; 32],
        }
    }

    pub fn current_label(&self) -> &str {
        core::str::from_utf8(&self.current_name[..self.current_len as usize]).unwrap_or("")
    }

    pub fn cancel(&mut self) {
        self.reader = None;
        self.writer = None;
        self.active = false;
    }

    pub fn start_copy_or_move(
        &mut self,
        clip: &ClipboardSet,
        dst_dev: DeviceKind,
        dst_base_rel: &str,
        override_single_leaf: Option<&str>,
    ) -> Result<(), &'static str> {
        if clip.count == 0 {
            return Err("Area de transferencia vazia.");
        }
        if !dst_dev.can_write() {
            return Err("Destino somente leitura.");
        }
        self.reset_meta(
            if clip.cut {
                TransferMode::Move
            } else {
                TransferMode::Copy
            },
            clip.src_dev,
            dst_dev,
        );

        self.clear_clipboard = clip.cut && override_single_leaf.is_none();
        let case_insensitive = matches!(dst_dev, DeviceKind::Mass | DeviceKind::Host);
        let mut cleanup_count = 0usize;
        for i in 0..clip.count {
            let item = &clip.items[i];
            let leaf = if i == 0 {
                override_single_leaf.unwrap_or(item.leaf_str())
            } else {
                item.leaf_str()
            };
            let mut dst_buf = [0u8; 192];
            let dst_rel = join_rel(dst_base_rel, leaf, &mut dst_buf);
            let same_path = if case_insensitive {
                item.rel_str().eq_ignore_ascii_case(dst_rel)
            } else {
                item.rel_str() == dst_rel
            };
            if clip.src_dev == dst_dev && same_path {
                return Err("Origem e destino sao identicos (mesmo caminho).");
            }
            if clip.src_dev == dst_dev
                && item.is_dir
                && is_subpath_of(dst_rel, item.rel_str(), case_insensitive)
            {
                return Err("Nao e possivel copiar pasta dentro dela mesma.");
            }
            self.expand_copy_tree(
                item.rel_str(),
                dst_rel,
                item.is_dir,
                item.size,
                &mut cleanup_count,
            )?;
        }

        if let Some(mc) = dst_dev.mc_port() {
            if let Ok(info) = mc.info() {
                if info.card_type == ps2::mc::McType::NoCard {
                    return Err("Slot sem Memory Card.");
                }
                if !info.formatted {
                    return Err("Memory Card nao formatado.");
                }
                let avail = (info.free_clusters.max(0) as u64) * 1024;
                if info.free_clusters >= 0 && self.bytes_total > avail {
                    return Err("Espaco insuficiente no Memory Card.");
                }
            }
        }

        if clip.cut {
            if self.task_count + cleanup_count > MAX_JOB_STEPS {
                return Err("Muitos itens para mover de uma vez (max 64).");
            }
            // Append post-copy delete cleanup in reverse order (files first, deepest dirs first).
            let mut k = cleanup_count;
            while k > 0 {
                k -= 1;
                self.tasks[self.task_count] = self.cleanup[k];
                self.task_count += 1;
            }
        }

        self.active = self.task_count > 0;
        Ok(())
    }

    pub fn start_delete(
        &mut self,
        dev: DeviceKind,
        base_rel: &str,
        items: &[FileItem],
    ) -> Result<(), &'static str> {
        if !dev.can_write() {
            return Err("Dispositivo somente leitura.");
        }
        self.reset_meta(TransferMode::Delete, dev, dev);

        let mut del_count = 0usize;
        for item in items {
            if item.is_parent {
                continue;
            }
            let mut rel_buf = [0u8; 192];
            let rel = join_rel(base_rel, item.name_str(), &mut rel_buf);
            self.expand_copy_tree(rel, rel, item.is_dir, item.size, &mut del_count)?;
        }
        // Reverse so deepest files/subdirs are deleted before parent directories.
        self.task_count = 0;
        let mut k = del_count;
        while k > 0 && self.task_count < MAX_JOB_STEPS {
            k -= 1;
            self.tasks[self.task_count] = self.cleanup[k];
            self.task_count += 1;
        }
        self.items_total = self.task_count;
        self.active = self.task_count > 0;
        Ok(())
    }

    fn reset_meta(&mut self, mode: TransferMode, src_dev: DeviceKind, dst_dev: DeviceKind) {
        self.active = false;
        self.mode = mode;
        self.src_dev = src_dev;
        self.dst_dev = dst_dev;
        self.task_count = 0;
        self.task_idx = 0;
        self.items_done = 0;
        self.items_total = 0;
        self.bytes_done = 0;
        self.bytes_total = 0;
        self.current_len = 0;
        self.reader = None;
        self.writer = None;
    }

    fn expand_copy_tree(
        &mut self,
        root_src: &str,
        root_dst: &str,
        root_is_dir: bool,
        root_size: u32,
        cleanup_count: &mut usize,
    ) -> Result<(), &'static str> {
        if !root_is_dir {
            if self.task_count >= MAX_JOB_STEPS || *cleanup_count >= MAX_JOB_STEPS {
                return Err("Fila de transferencia cheia.");
            }
            self.tasks[self.task_count] =
                StepTask::from_paths(root_src, root_dst, false, false, root_size);
            self.task_count += 1;
            self.cleanup[*cleanup_count] = StepTask::from_paths(root_src, "", false, true, 0);
            *cleanup_count += 1;
            self.items_total += 1;
            self.bytes_total += u64::from(root_size);
            return Ok(());
        }

        let mut sp = 1usize;
        self.dfs_stack[0] = DfsNode::new(root_src, root_dst, 0);
        let mut tmp_status = [0u8; 96];
        let mut tmp_len = 0usize;

        while sp > 0 {
            sp -= 1;
            let node = self.dfs_stack[sp];
            if self.task_count >= MAX_JOB_STEPS || *cleanup_count >= MAX_JOB_STEPS {
                return Err("Muitos arquivos na pasta (max 128).");
            }
            self.tasks[self.task_count] =
                StepTask::from_paths(node.src_str(), node.dst_str(), true, false, 0);
            self.task_count += 1;
            self.cleanup[*cleanup_count] =
                StepTask::from_paths(node.src_str(), "", true, true, 0);
            *cleanup_count += 1;
            self.items_total += 1;

            let (n, _, _, _) = scan_directory(
                self.src_dev,
                node.src_str(),
                &mut self.scan_scratch,
                &mut tmp_status,
                &mut tmp_len,
            );
            let cap = if self.src_dev.mc_port().is_some() { 64 } else { MAX_ENTRIES };
            if n >= cap {
                return Err("Pasta excede limite de itens suportado para operacao recursiva.");
            }
            for i in 0..n {
                let ent = self.scan_scratch[i];
                if ent.is_parent {
                    continue;
                }
                let mut sb = [0u8; 192];
                let mut db = [0u8; 192];
                let c_src = join_rel(node.src_str(), ent.name_str(), &mut sb);
                let c_dst = join_rel(node.dst_str(), ent.name_str(), &mut db);
                if ent.is_dir {
                    if (node.depth as usize) >= MAX_DIR_DEPTH || sp >= self.dfs_stack.len() {
                        return Err("Subpastas demais (max 6 niveis / 32 pendentes).");
                    }
                    self.dfs_stack[sp] = DfsNode::new(c_src, c_dst, node.depth + 1);
                    sp += 1;
                } else {
                    if self.task_count >= MAX_JOB_STEPS || *cleanup_count >= MAX_JOB_STEPS {
                        return Err("Muitos arquivos na pasta (max 128).");
                    }
                    self.tasks[self.task_count] =
                        StepTask::from_paths(c_src, c_dst, false, false, ent.size);
                    self.task_count += 1;
                    self.cleanup[*cleanup_count] =
                        StepTask::from_paths(c_src, "", false, true, 0);
                    *cleanup_count += 1;
                    self.items_total += 1;
                    self.bytes_total += u64::from(ent.size);
                }
            }
        }
        Ok(())
    }

    /// Executes up to `16 KB` of file I/O (or one folder/delete op) per frame for smooth 60 FPS UI.
    pub fn tick(&mut self) -> JobTickResult {
        if !self.active {
            return JobTickResult::Finished;
        }
        if self.task_idx >= self.task_count {
            self.active = false;
            return JobTickResult::Finished;
        }

        let task = self.tasks[self.task_idx];
        self.set_current_label(task.src_str());

        if task.is_cleanup_unlink {
            let res = remove_entry(self.src_dev, task.src_str(), task.is_dir);
            if let Err(e) = res {
                self.cancel();
                return JobTickResult::Error(e);
            }
            self.task_idx += 1;
            if matches!(self.mode, TransferMode::Delete) {
                self.items_done += 1;
            }
            return if self.task_idx >= self.task_count {
                self.active = false;
                JobTickResult::Finished
            } else {
                JobTickResult::Running
            };
        }

        if task.is_dir {
            if let Err(e) = make_dir(self.dst_dev, task.dst_str()) {
                self.cancel();
                return JobTickResult::Error(e);
            }
            self.task_idx += 1;
            self.items_done += 1;
            return if self.task_idx >= self.task_count {
                self.active = false;
                JobTickResult::Finished
            } else {
                JobTickResult::Running
            };
        }

        if self.reader.is_none() {
            match VfsReader::open(self.src_dev, task.src_str()) {
                Ok(r) => self.reader = Some(r),
                Err(e) => {
                    self.cancel();
                    return JobTickResult::Error(e);
                }
            }
            match VfsWriter::create(self.dst_dev, task.dst_str()) {
                Ok(w) => self.writer = Some(w),
                Err(e) => {
                    self.cancel();
                    return JobTickResult::Error(e);
                }
            }
        }

        for _ in 0..CHUNKS_PER_FRAME {
            let read_res = match self.reader.as_mut() {
                Some(r) => r.read_chunk(&mut self.dma_buf.0),
                None => break,
            };
            match read_res {
                Ok(0) => {
                    self.reader = None;
                    self.writer = None;
                    self.task_idx += 1;
                    self.items_done += 1;
                    break;
                }
                Ok(n) => {
                    let write_res = match self.writer.as_mut() {
                        Some(w) => w.write_all(&self.dma_buf.0[..n]),
                        None => Err("Writer fechado"),
                    };
                    if let Err(e) = write_res {
                        self.cancel();
                        return JobTickResult::Error(e);
                    }
                    self.bytes_done += n as u64;
                }
                Err(e) => {
                    self.cancel();
                    return JobTickResult::Error(e);
                }
            }
        }

        if self.task_idx >= self.task_count {
            self.active = false;
            JobTickResult::Finished
        } else {
            JobTickResult::Running
        }
    }

    fn set_current_label(&mut self, s: &str) {
        let mut buf = [0u8; 48];
        let leaf = s.rsplit('/').next().unwrap_or(s);
        let clipped = fmt_into(&mut buf, format_args!("{}", leaf));
        let n = clipped.len();
        self.current_name[..n].copy_from_slice(clipped.as_bytes());
        self.current_len = n as u8;
    }
}
