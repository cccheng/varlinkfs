//! Configuration for varlinkfs

use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub enum FallbackMode {
    #[default]
    Error,
    Literal,
    Empty,
    Default(String),
}

impl FromStr for FallbackMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "error" => Ok(FallbackMode::Error),
            "literal" => Ok(FallbackMode::Literal),
            "empty" => Ok(FallbackMode::Empty),
            _ if s.starts_with("default:") => Ok(FallbackMode::Default(s[8..].to_string())),
            _ => Err(format!("Invalid fallback mode: {}", s)),
        }
    }
}

/// Configuration for the varlinkfs filesystem
#[derive(Debug, Clone)]
pub struct VarlinkConfig {
    /// Mount point path
    pub mountpoint: PathBuf,

    /// Whether to allow creating new symlinks at runtime via ln -s
    pub allow_create: bool,

    /// Whether to allow removing symlinks via rm
    pub allow_remove: bool,

    /// Default fallback behavior when env var is missing
    pub fallback_mode: FallbackMode,

    /// Time-to-live for cached attributes (0 = no caching)
    pub attr_ttl: Duration,

    /// Time-to-live for cached directory entries (0 = no caching)
    pub entry_ttl: Duration,

    /// Allow other users to access the filesystem (requires user_allow_other in /etc/fuse.conf)
    pub allow_other: bool,

    /// Run in foreground (don't daemonize)
    pub foreground: bool,

    /// Enable debug logging
    pub debug: bool,

    /// Initial symlinks to create (name -> template)
    pub initial_symlinks: Vec<(String, String)>,
}

impl Default for VarlinkConfig {
    fn default() -> Self {
        Self {
            mountpoint: PathBuf::new(),
            allow_create: true,
            allow_remove: true,
            fallback_mode: FallbackMode::default(),
            attr_ttl: Duration::from_secs(1),
            entry_ttl: Duration::from_secs(0), // No caching for entries by default
            allow_other: false,
            foreground: false,
            debug: false,
            initial_symlinks: Vec::new(),
        }
    }
}

impl VarlinkConfig {
    /// Create a new configuration with the given mountpoint
    pub fn new(mountpoint: PathBuf) -> Self {
        Self {
            mountpoint,
            ..Default::default()
        }
    }

    /// Builder pattern: set allow_create
    pub fn with_allow_create(mut self, allow: bool) -> Self {
        self.allow_create = allow;
        self
    }

    /// Builder pattern: set allow_remove
    pub fn with_allow_remove(mut self, allow: bool) -> Self {
        self.allow_remove = allow;
        self
    }

    /// Builder pattern: set fallback mode
    pub fn with_fallback_mode(mut self, mode: FallbackMode) -> Self {
        self.fallback_mode = mode;
        self
    }

    /// Builder pattern: set allow_other
    pub fn with_allow_other(mut self, allow: bool) -> Self {
        self.allow_other = allow;
        self
    }

    /// Builder pattern: set foreground
    pub fn with_foreground(mut self, fg: bool) -> Self {
        self.foreground = fg;
        self
    }

    /// Builder pattern: set debug
    pub fn with_debug(mut self, debug: bool) -> Self {
        self.debug = debug;
        self
    }

    /// Builder pattern: add initial symlink
    pub fn with_symlink(mut self, name: String, template: String) -> Self {
        self.initial_symlinks.push((name, template));
        self
    }
}
