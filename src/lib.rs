//! # varlinkfs
//!
//! A FUSE filesystem that provides variant symlinks - symbolic links that resolve
//! differently based on the calling process's environment variables.
//!
//! ## Overview
//!
//! Variant symlinks are symbolic links that behave differently depending on details
//! of the process that reads or follows the link. This implementation uses environment
//! variables to determine the symlink target, following the DragonFly BSD style syntax.
//!
//! ## Example
//!
//! ```bash
//! # Mount the filesystem
//! varlinkfs /mnt/varlink
//!
//! # Create a variant symlink with template
//! ln -s '/opt/${VERSION}/bin' /mnt/varlink/app-bin
//!
//! # Different processes see different targets
//! VERSION=1.0 readlink /mnt/varlink/app-bin  # -> /opt/1.0/bin
//! VERSION=2.0 readlink /mnt/varlink/app-bin  # -> /opt/2.0/bin
//! ```
//!
//! ## Template Syntax
//!
//! Symlink targets can contain variable references:
//! - `${VAR_NAME}` - Substituted with the value of VAR_NAME from the calling process
//! - `$VAR_NAME` - Alternative syntax (must be followed by non-alphanumeric char)
//!
//! If a variable is not set, the behavior depends on the configured fallback mode.

pub mod config;
pub mod env;
pub mod fs;
pub mod inode;
pub mod template;

pub use config::{FallbackMode, VarlinkConfig};
pub use fs::VarlinkFs;
pub use inode::VarSymlink;
