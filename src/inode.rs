//! Inode management for varlinkfs

use fuser::FileType;
use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Root inode number (defined by FUSE)
pub const ROOT_INO: u64 = fuser::FUSE_ROOT_ID;

/// First available inode number for symlinks
const FIRST_SYMLINK_INO: u64 = 2;

/// A variant symlink entry
#[derive(Debug, Clone)]
pub struct VarSymlink {
    /// Inode number
    pub ino: u64,
    /// Symlink name (filename in the root directory)
    pub name: String,
    /// Template with variable references (e.g., "/opt/${VERSION}/bin")
    pub template: String,
    /// Creation time
    pub created: SystemTime,
    /// Last modification time
    pub modified: SystemTime,
}

impl VarSymlink {
    /// Create a new variant symlink
    pub fn new(ino: u64, name: String, template: String) -> Self {
        let now = SystemTime::now();
        Self {
            ino,
            name,
            template,
            created: now,
            modified: now,
        }
    }

    pub fn file_attr(&self, uid: u32, gid: u32) -> fuser::FileAttr {
        fuser::FileAttr {
            ino: self.ino,
            size: self.template.len() as u64,
            blocks: 0,
            atime: self.modified,
            mtime: self.modified,
            ctime: self.modified,
            crtime: self.created,
            kind: FileType::Symlink,
            perm: 0o777,
            nlink: 1,
            uid,
            gid,
            rdev: 0,
            blksize: 512,
            flags: 0,
        }
    }
}

/// Manages inodes for the filesystem
pub struct InodeManager {
    /// Next available inode number
    next_ino: AtomicU64,
    /// Generation counter (incremented on inode number wraparound)
    generation: AtomicU64,
    /// Inode -> Symlink mapping
    inodes: RwLock<HashMap<u64, VarSymlink>>,
    /// Name -> Inode mapping for lookups
    name_to_ino: RwLock<HashMap<String, u64>>,
}

impl Default for InodeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InodeManager {
    /// Create a new inode manager
    pub fn new() -> Self {
        Self {
            next_ino: AtomicU64::new(FIRST_SYMLINK_INO),
            generation: AtomicU64::new(0),
            inodes: RwLock::new(HashMap::new()),
            name_to_ino: RwLock::new(HashMap::new()),
        }
    }

    /// Allocate a new inode number
    fn alloc_ino(&self) -> (u64, u64) {
        let ino = self.next_ino.fetch_add(1, Ordering::SeqCst);

        // Handle wraparound (very unlikely but be safe)
        if ino == 0 {
            self.next_ino.store(FIRST_SYMLINK_INO, Ordering::SeqCst);
            self.generation.fetch_add(1, Ordering::SeqCst);
        }

        let generation = self.generation.load(Ordering::SeqCst);
        (ino, generation)
    }

    /// Get current generation
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Create a new symlink
    ///
    /// Returns the new inode number and generation, or None if name already exists
    pub fn create_symlink(&self, name: String, template: String) -> Option<(u64, u64)> {
        // Check if name already exists
        {
            let name_map = self.name_to_ino.read().unwrap();
            if name_map.contains_key(&name) {
                return None;
            }
        }

        let (ino, generation) = self.alloc_ino();
        let symlink = VarSymlink::new(ino, name.clone(), template);

        {
            let mut inodes = self.inodes.write().unwrap();
            let mut name_map = self.name_to_ino.write().unwrap();

            // Double-check in case of race
            if name_map.contains_key(&name) {
                return None;
            }

            inodes.insert(ino, symlink);
            name_map.insert(name, ino);
        }

        Some((ino, generation))
    }

    /// Look up a symlink by name
    pub fn lookup_by_name(&self, name: &str) -> Option<VarSymlink> {
        let name_map = self.name_to_ino.read().unwrap();
        let ino = name_map.get(name)?;
        let inodes = self.inodes.read().unwrap();
        inodes.get(ino).cloned()
    }

    /// Look up a symlink by inode
    pub fn lookup_by_ino(&self, ino: u64) -> Option<VarSymlink> {
        let inodes = self.inodes.read().unwrap();
        inodes.get(&ino).cloned()
    }

    /// Remove a symlink by name
    ///
    /// Returns the removed symlink, or None if not found
    pub fn remove_by_name(&self, name: &str) -> Option<VarSymlink> {
        let mut name_map = self.name_to_ino.write().unwrap();
        let ino = name_map.remove(name)?;

        let mut inodes = self.inodes.write().unwrap();
        inodes.remove(&ino)
    }

    /// Remove a symlink by inode
    ///
    /// Returns the removed symlink, or None if not found
    pub fn remove_by_ino(&self, ino: u64) -> Option<VarSymlink> {
        let mut inodes = self.inodes.write().unwrap();
        let symlink = inodes.remove(&ino)?;

        let mut name_map = self.name_to_ino.write().unwrap();
        name_map.remove(&symlink.name);

        Some(symlink)
    }

    /// Check if a name exists
    pub fn name_exists(&self, name: &str) -> bool {
        let name_map = self.name_to_ino.read().unwrap();
        name_map.contains_key(name)
    }

    /// Check if an inode exists
    pub fn ino_exists(&self, ino: u64) -> bool {
        let inodes = self.inodes.read().unwrap();
        inodes.contains_key(&ino)
    }

    /// Get all symlink names (for readdir)
    pub fn list_names(&self) -> Vec<(String, u64)> {
        let name_map = self.name_to_ino.read().unwrap();
        name_map
            .iter()
            .map(|(name, &ino)| (name.clone(), ino))
            .collect()
    }

    /// Get number of symlinks
    pub fn len(&self) -> usize {
        let inodes = self.inodes.read().unwrap();
        inodes.len()
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Clear all symlinks
    pub fn clear(&self) {
        let mut inodes = self.inodes.write().unwrap();
        let mut name_map = self.name_to_ino.write().unwrap();
        inodes.clear();
        name_map.clear();
    }
}

pub fn root_dir_attr(uid: u32, gid: u32) -> fuser::FileAttr {
    fuser::FileAttr {
        ino: ROOT_INO,
        size: 0,
        blocks: 0,
        atime: UNIX_EPOCH,
        mtime: UNIX_EPOCH,
        ctime: UNIX_EPOCH,
        crtime: UNIX_EPOCH,
        kind: FileType::Directory,
        perm: 0o755,
        nlink: 2,
        uid,
        gid,
        rdev: 0,
        blksize: 512,
        flags: 0,
    }
}

/// Default TTL for attributes
pub const DEFAULT_TTL: Duration = Duration::from_secs(1);

/// No TTL (immediate expiry)
pub const NO_TTL: Duration = Duration::from_secs(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_symlink() {
        let manager = InodeManager::new();

        let result = manager.create_symlink("test".to_string(), "/opt/${VERSION}".to_string());
        assert!(result.is_some());

        let (ino, _gen) = result.unwrap();
        assert!(ino >= FIRST_SYMLINK_INO);

        let symlink = manager.lookup_by_ino(ino).unwrap();
        assert_eq!(symlink.name, "test");
        assert_eq!(symlink.template, "/opt/${VERSION}");
    }

    #[test]
    fn test_duplicate_name() {
        let manager = InodeManager::new();

        let result1 = manager.create_symlink("test".to_string(), "/path1".to_string());
        assert!(result1.is_some());

        let result2 = manager.create_symlink("test".to_string(), "/path2".to_string());
        assert!(result2.is_none());
    }

    #[test]
    fn test_lookup_by_name() {
        let manager = InodeManager::new();
        manager.create_symlink("mylink".to_string(), "/target".to_string());

        let symlink = manager.lookup_by_name("mylink");
        assert!(symlink.is_some());
        assert_eq!(symlink.unwrap().template, "/target");

        let missing = manager.lookup_by_name("nonexistent");
        assert!(missing.is_none());
    }

    #[test]
    fn test_remove_symlink() {
        let manager = InodeManager::new();
        let (ino, _) = manager
            .create_symlink("toremove".to_string(), "/target".to_string())
            .unwrap();

        assert!(manager.ino_exists(ino));
        assert!(manager.name_exists("toremove"));

        let removed = manager.remove_by_name("toremove");
        assert!(removed.is_some());

        assert!(!manager.ino_exists(ino));
        assert!(!manager.name_exists("toremove"));
    }

    #[test]
    fn test_list_names() {
        let manager = InodeManager::new();
        manager.create_symlink("a".to_string(), "/a".to_string());
        manager.create_symlink("b".to_string(), "/b".to_string());
        manager.create_symlink("c".to_string(), "/c".to_string());

        let names = manager.list_names();
        assert_eq!(names.len(), 3);

        let name_set: std::collections::HashSet<_> =
            names.iter().map(|(n, _)| n.as_str()).collect();
        assert!(name_set.contains("a"));
        assert!(name_set.contains("b"));
        assert!(name_set.contains("c"));
    }

    #[test]
    fn test_file_attr() {
        let symlink = VarSymlink::new(42, "test".to_string(), "/long/path/here".to_string());
        let attr = symlink.file_attr(1000, 1000);

        assert_eq!(attr.ino, 42);
        assert_eq!(attr.kind, FileType::Symlink);
        assert_eq!(attr.perm, 0o777);
        assert_eq!(attr.size, "/long/path/here".len() as u64);
        assert_eq!(attr.uid, 1000);
        assert_eq!(attr.gid, 1000);
    }
}
