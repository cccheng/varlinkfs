//! Environment variable reading from /proc/<pid>/environ

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use thiserror::Error;

/// Errors that can occur when reading process environment
#[derive(Error, Debug)]
pub enum EnvError {
    #[error("failed to open /proc/{pid}/environ: {source}")]
    OpenFailed {
        pid: u32,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to read /proc/{pid}/environ: {source}")]
    ReadFailed {
        pid: u32,
        #[source]
        source: std::io::Error,
    },

    #[error("process {pid} not found or access denied")]
    ProcessNotFound { pid: u32 },
}

/// Read environment variables from a process via /proc/<pid>/environ
///
/// The environ file contains null-terminated KEY=VALUE pairs.
///
/// # Arguments
/// * `pid` - Process ID to read environment from
///
/// # Returns
/// * `Ok(HashMap)` - Map of environment variable names to values
/// * `Err(EnvError)` - If the environment cannot be read
///
/// # Example
/// ```ignore
/// let env = read_process_env(1234)?;
/// if let Some(path) = env.get("PATH") {
///     println!("PATH = {}", path);
/// }
/// ```
pub fn read_process_env(pid: u32) -> Result<HashMap<String, String>, EnvError> {
    let path = format!("/proc/{}/environ", pid);

    let file = File::open(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound
            || e.kind() == std::io::ErrorKind::PermissionDenied
        {
            EnvError::ProcessNotFound { pid }
        } else {
            EnvError::OpenFailed { pid, source: e }
        }
    })?;

    let mut reader = BufReader::new(file);
    let mut content = Vec::new();
    reader
        .read_to_end(&mut content)
        .map_err(|e| EnvError::ReadFailed { pid, source: e })?;

    Ok(parse_environ(&content))
}

/// Parse the contents of /proc/<pid>/environ into a HashMap
///
/// Format: KEY1=VALUE1\0KEY2=VALUE2\0...
fn parse_environ(content: &[u8]) -> HashMap<String, String> {
    let mut env = HashMap::new();

    for entry in content.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }

        // Find the first '=' which separates key from value
        if let Some(pos) = entry.iter().position(|&b| b == b'=') {
            // Key is everything before '='
            let key = String::from_utf8_lossy(&entry[..pos]).into_owned();
            // Value is everything after '='
            let value = String::from_utf8_lossy(&entry[pos + 1..]).into_owned();

            // Only insert if key is non-empty
            if !key.is_empty() {
                env.insert(key, value);
            }
        }
    }

    env
}

/// Get a specific environment variable from a process
///
/// This is a convenience function that reads the full environment
/// and returns just the requested variable.
///
/// # Arguments
/// * `pid` - Process ID
/// * `var_name` - Name of the environment variable
///
/// # Returns
/// * `Ok(Some(value))` - If the variable exists
/// * `Ok(None)` - If the variable doesn't exist
/// * `Err(EnvError)` - If the environment cannot be read
pub fn get_process_env_var(pid: u32, var_name: &str) -> Result<Option<String>, EnvError> {
    let env = read_process_env(pid)?;
    Ok(env.get(var_name).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_environ_basic() {
        let content = b"PATH=/usr/bin\0HOME=/home/user\0";
        let env = parse_environ(content);

        assert_eq!(env.get("PATH"), Some(&"/usr/bin".to_string()));
        assert_eq!(env.get("HOME"), Some(&"/home/user".to_string()));
    }

    #[test]
    fn test_parse_environ_empty_value() {
        let content = b"EMPTY=\0NONEMPTY=value\0";
        let env = parse_environ(content);

        assert_eq!(env.get("EMPTY"), Some(&"".to_string()));
        assert_eq!(env.get("NONEMPTY"), Some(&"value".to_string()));
    }

    #[test]
    fn test_parse_environ_value_with_equals() {
        let content = b"EQUATION=a=b=c\0";
        let env = parse_environ(content);

        assert_eq!(env.get("EQUATION"), Some(&"a=b=c".to_string()));
    }

    #[test]
    fn test_parse_environ_empty() {
        let content = b"";
        let env = parse_environ(content);

        assert!(env.is_empty());
    }

    #[test]
    fn test_parse_environ_trailing_null() {
        let content = b"VAR=value\0\0\0";
        let env = parse_environ(content);

        assert_eq!(env.len(), 1);
        assert_eq!(env.get("VAR"), Some(&"value".to_string()));
    }

    #[test]
    fn test_read_own_process_env() {
        // We can read our own environment
        let pid = std::process::id();
        let result = read_process_env(pid);
        assert!(result.is_ok());

        let env = result.unwrap();
        // PATH should almost always be set
        // But don't fail the test if it's not
        if std::env::var("PATH").is_ok() {
            assert!(env.contains_key("PATH"));
        }
    }
}
