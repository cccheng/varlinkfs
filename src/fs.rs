use crate::config::VarlinkConfig;
use crate::env::read_process_env;
use crate::inode::{InodeManager, ROOT_INO, root_dir_attr};
use crate::template::{ResolveResult, resolve_template};
use fuser::{
    FileType, Filesystem, ReplyAttr, ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry, Request,
};
use libc::{EEXIST, EINVAL, ENOENT, ENOTDIR, EPERM};
use log::debug;
use nix::unistd::{Gid, Uid};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;

const FSNAME: &str = "varlinkfs";

pub struct VarlinkFs {
    inodes: InodeManager,
    config: VarlinkConfig,
    uid: u32,
    gid: u32,
}

impl VarlinkFs {
    pub fn new(config: VarlinkConfig) -> Self {
        let inodes = InodeManager::new();

        for (name, template) in &config.initial_symlinks {
            inodes.create_symlink(name.clone(), template.clone());
        }

        Self {
            inodes,
            config,
            uid: Uid::current().as_raw(),
            gid: Gid::current().as_raw(),
        }
    }

    fn resolve_for_pid(&self, template: &str, pid: u32) -> Option<String> {
        let env = read_process_env(pid).unwrap_or_else(|e| {
            debug!("Failed to read env for pid {}: {}", pid, e);
            HashMap::new()
        });

        match resolve_template(template, &env, &self.config.fallback_mode) {
            ResolveResult::Resolved(path) => Some(path),
            ResolveResult::MissingVariable(var) => {
                debug!("Missing variable {} for pid {}", var, pid);
                None
            }
        }
    }

    pub fn mount(self, mountpoint: &Path) -> std::io::Result<fuser::BackgroundSession> {
        let mut options = vec![
            fuser::MountOption::FSName(FSNAME.to_string()),
            fuser::MountOption::DefaultPermissions,
        ];

        if self.config.allow_other {
            options.push(fuser::MountOption::AllowOther);
        }

        if !self.config.allow_create {
            options.push(fuser::MountOption::RO);
        }

        fuser::spawn_mount2(self, mountpoint, &options)
    }

    pub fn mount_foreground(self, mountpoint: &Path) -> std::io::Result<()> {
        let mut options = vec![
            fuser::MountOption::FSName(FSNAME.to_string()),
            fuser::MountOption::DefaultPermissions,
        ];

        if self.config.allow_other {
            options.push(fuser::MountOption::AllowOther);
        }

        if !self.config.allow_create {
            options.push(fuser::MountOption::RO);
        }

        fuser::mount2(self, mountpoint, &options)
    }
}

impl Filesystem for VarlinkFs {
    fn lookup(&mut self, _req: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEntry) {
        if parent != ROOT_INO {
            reply.error(ENOENT);
            return;
        }

        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(ENOENT);
                return;
            }
        };

        match self.inodes.lookup_by_name(name_str) {
            Some(symlink) => {
                let attr = symlink.file_attr(self.uid, self.gid);
                reply.entry(&self.config.entry_ttl, &attr, self.inodes.generation());
            }
            None => {
                reply.error(ENOENT);
            }
        }
    }

    fn getattr(&mut self, _req: &Request<'_>, ino: u64, _fh: Option<u64>, reply: ReplyAttr) {
        if ino == ROOT_INO {
            reply.attr(&self.config.attr_ttl, &root_dir_attr(self.uid, self.gid));
            return;
        }

        match self.inodes.lookup_by_ino(ino) {
            Some(symlink) => {
                reply.attr(
                    &self.config.attr_ttl,
                    &symlink.file_attr(self.uid, self.gid),
                );
            }
            None => {
                reply.error(ENOENT);
            }
        }
    }

    fn readlink(&mut self, req: &Request<'_>, ino: u64, reply: ReplyData) {
        let symlink = match self.inodes.lookup_by_ino(ino) {
            Some(s) => s,
            None => {
                reply.error(ENOENT);
                return;
            }
        };

        let pid = req.pid();

        match self.resolve_for_pid(&symlink.template, pid) {
            Some(target) => {
                debug!("readlink({}) pid={} -> {}", symlink.name, pid, target);
                reply.data(target.as_bytes());
            }
            None => {
                reply.error(ENOENT);
            }
        }
    }

    fn readdir(
        &mut self,
        _req: &Request<'_>,
        ino: u64,
        _fh: u64,
        offset: i64,
        mut reply: ReplyDirectory,
    ) {
        if ino != ROOT_INO {
            reply.error(ENOTDIR);
            return;
        }

        let mut entries: Vec<(u64, FileType, String)> = vec![
            (ROOT_INO, FileType::Directory, ".".to_string()),
            (ROOT_INO, FileType::Directory, "..".to_string()),
        ];

        for (name, ino) in self.inodes.list_names() {
            entries.push((ino, FileType::Symlink, name));
        }

        for (i, (ino, kind, name)) in entries.into_iter().enumerate().skip(offset as usize) {
            let next_offset = (i + 1) as i64;
            if reply.add(ino, next_offset, kind, &name) {
                break;
            }
        }

        reply.ok();
    }

    fn symlink(
        &mut self,
        _req: &Request<'_>,
        parent: u64,
        link_name: &OsStr,
        target: &Path,
        reply: ReplyEntry,
    ) {
        if !self.config.allow_create {
            reply.error(EPERM);
            return;
        }

        if parent != ROOT_INO {
            reply.error(EPERM);
            return;
        }

        let name = match link_name.to_str() {
            Some(s) => s.to_string(),
            None => {
                reply.error(EINVAL);
                return;
            }
        };

        let template = target.to_string_lossy().to_string();

        match self.inodes.create_symlink(name, template) {
            Some((ino, generation)) => {
                let symlink = self.inodes.lookup_by_ino(ino).unwrap();
                reply.entry(
                    &self.config.entry_ttl,
                    &symlink.file_attr(self.uid, self.gid),
                    generation,
                );
            }
            None => {
                reply.error(EEXIST);
            }
        }
    }

    fn unlink(&mut self, _req: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEmpty) {
        if !self.config.allow_remove {
            reply.error(EPERM);
            return;
        }

        if parent != ROOT_INO {
            reply.error(ENOENT);
            return;
        }

        let name_str = match name.to_str() {
            Some(s) => s,
            None => {
                reply.error(ENOENT);
                return;
            }
        };

        match self.inodes.remove_by_name(name_str) {
            Some(_) => reply.ok(),
            None => reply.error(ENOENT),
        }
    }

    fn statfs(&mut self, _req: &Request<'_>, _ino: u64, reply: fuser::ReplyStatfs) {
        reply.statfs(0, 0, 0, 0, 0, 512, 255, 0);
    }

    fn access(&mut self, _req: &Request<'_>, ino: u64, _mask: i32, reply: ReplyEmpty) {
        if ino == ROOT_INO || self.inodes.ino_exists(ino) {
            reply.ok();
        } else {
            reply.error(ENOENT);
        }
    }

    fn destroy(&mut self) {
        debug!("varlinkfs destroyed");
        self.inodes.clear();
    }
}
