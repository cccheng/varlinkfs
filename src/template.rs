//! Template parsing and variable substitution for variant symlinks
//!
//! Supports DragonFly BSD style variable references:
//! - `${VAR_NAME}` - Braced syntax, preferred
//! - `$VAR_NAME` - Unbraced syntax (terminated by non-alphanumeric/underscore)

use crate::config::FallbackMode;
use regex::{Captures, Regex};
use std::collections::HashMap;
use std::sync::LazyLock;

/// Regex pattern for variable references
/// Matches either ${VAR_NAME} or $VAR_NAME
static VAR_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    // Match ${VAR} or $VAR where VAR starts with letter/underscore and contains alphanumeric/underscore
    Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)").unwrap()
});

/// Result of template resolution
#[derive(Debug, Clone, PartialEq)]
pub enum ResolveResult {
    /// Successfully resolved to a path
    Resolved(String),
    /// A required variable was missing (when fallback mode is Error)
    MissingVariable(String),
}

/// Check if a template contains any variable references
pub fn has_variables(template: &str) -> bool {
    VAR_PATTERN.is_match(template)
}

/// Extract all variable names from a template
pub fn extract_variables(template: &str) -> Vec<String> {
    VAR_PATTERN
        .captures_iter(template)
        .map(|cap| {
            // Group 1 is ${VAR}, Group 2 is $VAR
            cap.get(1)
                .or_else(|| cap.get(2))
                .map(|m| m.as_str().to_string())
                .unwrap_or_default()
        })
        .collect()
}

/// Resolve a template by substituting environment variables
///
/// # Arguments
/// * `template` - The template string with variable references
/// * `env` - Environment variables from the calling process
/// * `fallback` - What to do when a variable is not set
///
/// # Returns
/// * `ResolveResult::Resolved(path)` - Successfully resolved path
/// * `ResolveResult::MissingVariable(name)` - Variable was missing (fallback = Error)
pub fn resolve_template(
    template: &str,
    env: &HashMap<String, String>,
    fallback: &FallbackMode,
) -> ResolveResult {
    let mut missing_var: Option<String> = None;

    let result = VAR_PATTERN.replace_all(template, |caps: &Captures| {
        // Get the variable name from either group 1 (${VAR}) or group 2 ($VAR)
        let var_name = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");

        // Look up the variable in the environment
        match env.get(var_name) {
            Some(value) => value.clone(),
            None => {
                // Variable not found, use fallback
                match fallback {
                    FallbackMode::Error => {
                        if missing_var.is_none() {
                            missing_var = Some(var_name.to_string());
                        }
                        String::new() // Will be ignored since we return MissingVariable
                    }
                    FallbackMode::Literal => {
                        // Keep the original text
                        caps.get(0).map(|m| m.as_str()).unwrap_or("").to_string()
                    }
                    FallbackMode::Empty => String::new(),
                    FallbackMode::Default(default) => default.clone(),
                }
            }
        }
    });

    if let Some(var_name) = missing_var {
        ResolveResult::MissingVariable(var_name)
    } else {
        ResolveResult::Resolved(result.into_owned())
    }
}

/// Resolve a template, returning None if any variable is missing (Error mode only)
pub fn try_resolve_template(
    template: &str,
    env: &HashMap<String, String>,
    fallback: &FallbackMode,
) -> Option<String> {
    match resolve_template(template, env, fallback) {
        ResolveResult::Resolved(path) => Some(path),
        ResolveResult::MissingVariable(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn test_has_variables() {
        assert!(has_variables("/opt/${VERSION}/bin"));
        assert!(has_variables("/opt/$VERSION/bin"));
        assert!(has_variables("$HOME"));
        assert!(has_variables("${HOME}"));
        assert!(!has_variables("/opt/bin"));
        assert!(!has_variables(""));
        assert!(!has_variables("$ not a var"));
        assert!(!has_variables("${} empty"));
    }

    #[test]
    fn test_extract_variables() {
        let vars = extract_variables("/opt/${VERSION}/lib/${ARCH}/bin");
        assert_eq!(vars, vec!["VERSION", "ARCH"]);

        let vars = extract_variables("$HOME/.config/$APP");
        assert_eq!(vars, vec!["HOME", "APP"]);

        let vars = extract_variables("/static/path");
        assert!(vars.is_empty());
    }

    #[test]
    fn test_resolve_braced_syntax() {
        let env = make_env(&[("VERSION", "1.0"), ("ARCH", "x86_64")]);

        let result = resolve_template("/opt/${VERSION}/bin", &env, &FallbackMode::Error);
        assert_eq!(result, ResolveResult::Resolved("/opt/1.0/bin".to_string()));

        let result = resolve_template("/opt/${VERSION}/lib/${ARCH}", &env, &FallbackMode::Error);
        assert_eq!(
            result,
            ResolveResult::Resolved("/opt/1.0/lib/x86_64".to_string())
        );
    }

    #[test]
    fn test_resolve_unbraced_syntax() {
        let env = make_env(&[("HOME", "/home/user"), ("USER", "testuser")]);

        let result = resolve_template("$HOME/.config", &env, &FallbackMode::Error);
        assert_eq!(
            result,
            ResolveResult::Resolved("/home/user/.config".to_string())
        );

        let result = resolve_template("$HOME/$USER", &env, &FallbackMode::Error);
        assert_eq!(
            result,
            ResolveResult::Resolved("/home/user/testuser".to_string())
        );
    }

    #[test]
    fn test_resolve_missing_error_mode() {
        let env = make_env(&[("VERSION", "1.0")]);

        let result = resolve_template("/opt/${MISSING}/bin", &env, &FallbackMode::Error);
        assert_eq!(
            result,
            ResolveResult::MissingVariable("MISSING".to_string())
        );
    }

    #[test]
    fn test_resolve_missing_literal_mode() {
        let env = make_env(&[("VERSION", "1.0")]);

        let result = resolve_template("/opt/${MISSING}/bin", &env, &FallbackMode::Literal);
        assert_eq!(
            result,
            ResolveResult::Resolved("/opt/${MISSING}/bin".to_string())
        );
    }

    #[test]
    fn test_resolve_missing_empty_mode() {
        let env = make_env(&[("VERSION", "1.0")]);

        let result = resolve_template("/opt/${MISSING}/bin", &env, &FallbackMode::Empty);
        assert_eq!(result, ResolveResult::Resolved("/opt//bin".to_string()));
    }

    #[test]
    fn test_resolve_missing_default_mode() {
        let env = make_env(&[("VERSION", "1.0")]);

        let result = resolve_template(
            "/opt/${MISSING}/bin",
            &env,
            &FallbackMode::Default("default".to_string()),
        );
        assert_eq!(
            result,
            ResolveResult::Resolved("/opt/default/bin".to_string())
        );
    }

    #[test]
    fn test_resolve_no_variables() {
        let env = make_env(&[]);

        let result = resolve_template("/static/path", &env, &FallbackMode::Error);
        assert_eq!(result, ResolveResult::Resolved("/static/path".to_string()));
    }

    #[test]
    fn test_resolve_empty_value() {
        let env = make_env(&[("EMPTY", "")]);

        let result = resolve_template("/opt/${EMPTY}/bin", &env, &FallbackMode::Error);
        assert_eq!(result, ResolveResult::Resolved("/opt//bin".to_string()));
    }

    #[test]
    fn test_resolve_adjacent_variables() {
        let env = make_env(&[("A", "hello"), ("B", "world")]);

        let result = resolve_template("${A}${B}", &env, &FallbackMode::Error);
        assert_eq!(result, ResolveResult::Resolved("helloworld".to_string()));

        let result = resolve_template("$A$B", &env, &FallbackMode::Error);
        assert_eq!(result, ResolveResult::Resolved("helloworld".to_string()));
    }

    #[test]
    fn test_try_resolve_template() {
        let env = make_env(&[("VERSION", "1.0")]);

        let result = try_resolve_template("/opt/${VERSION}/bin", &env, &FallbackMode::Error);
        assert_eq!(result, Some("/opt/1.0/bin".to_string()));

        let result = try_resolve_template("/opt/${MISSING}/bin", &env, &FallbackMode::Error);
        assert_eq!(result, None);
    }
}
