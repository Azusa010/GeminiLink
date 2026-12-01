use crate::config::{RootConfig, TokenConfig};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ResolvedTarget {
    pub root_alias: String,
    pub root_canonical: PathBuf,
    pub target_path: PathBuf,
    pub relative_path: String,
    pub read_only: bool,
}

/// Resolve an incoming `(root_alias, rel_path)` pair strictly within an authorized root directory.
/// Prevents `..` traversal, absolute path injection, symlink escape, and sensitive file access.
pub fn resolve_path(
    token: &TokenConfig,
    root_alias: Option<&str>,
    rel_path: &str,
    blocked_patterns: &[String],
    require_exists: bool,
    require_writable: bool,
) -> Result<ResolvedTarget, String> {
    let root_cfg: &RootConfig = match root_alias {
        Some(alias) if !alias.is_empty() => token
            .roots
            .iter()
            .find(|r| r.alias == alias)
            .ok_or_else(|| format!("Unknown or unauthorized root alias: '{}'", alias))?,
        _ => token
            .roots
            .first()
            .ok_or_else(|| "No authorized roots configured for this token".to_string())?,
    };

    if require_writable && root_cfg.read_only {
        return Err(format!("Root '{}' is configured as read-only", root_cfg.alias));
    }

    let root_canonical = std::fs::canonicalize(&root_cfg.path).map_err(|e| {
        format!(
            "Authorized root '{}' ({}) is inaccessible: {}",
            root_cfg.alias,
            root_cfg.path.display(),
            e
        )
    })?;

    // Normalize relative path and reject absolute paths or parent traversal.
    let cleaned_rel = sanitize_relative_path(rel_path)?;
    let candidate = if cleaned_rel.as_os_str().is_empty() {
        root_canonical.clone()
    } else {
        root_canonical.join(&cleaned_rel)
    };

    // Verify canonical boundary (walk up to nearest existing ancestor for new files).
    let verified_path = if candidate.exists() {
        let canon = std::fs::canonicalize(&candidate)
            .map_err(|e| format!("Failed to resolve path: {}", e))?;
        if !canon.starts_with(&root_canonical) {
            return Err("Path escapes authorized root directory (symlink or traversal blocked)".into());
        }
        canon
    } else if require_exists {
        return Err(format!("Path does not exist: '{}'", rel_path));
    } else {
        // Check nearest existing ancestor to ensure no symlink escape along parent chain.
        let mut ancestor = candidate.parent();
        while let Some(p) = ancestor {
            if p.exists() {
                let canon_parent = std::fs::canonicalize(p)
                    .map_err(|e| format!("Failed to resolve parent directory: {}", e))?;
                if !canon_parent.starts_with(&root_canonical) {
                    return Err("Parent directory escapes authorized root".into());
                }
                break;
            }
            ancestor = p.parent();
        }
        candidate
    };

    let rel_unix = verified_path
        .strip_prefix(&root_canonical)
        .map_err(|_| "Resolved path is outside authorized root".to_string())?
        .to_string_lossy()
        .replace('\\', "/");

    if is_blocked_path(&rel_unix, blocked_patterns) {
        return Err(format!(
            "Access to sensitive path '{}' is blocked by security policy",
            rel_unix
        ));
    }

    Ok(ResolvedTarget {
        root_alias: root_cfg.alias.clone(),
        root_canonical,
        target_path: verified_path,
        relative_path: rel_unix,
        read_only: root_cfg.read_only,
    })
}

fn sanitize_relative_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed == "." || trimmed == "/" {
        return Ok(PathBuf::new());
    }
    let path = Path::new(&trimmed);
    if path.is_absolute() {
        return Err("Absolute paths are not allowed; use a path relative to the authorized root".into());
    }
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err("Parent directory traversal ('..') is forbidden".into());
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("Drive prefixes and root paths are forbidden".into());
            }
        }
    }
    Ok(out)
}

pub fn is_blocked_path(rel_unix: &str, patterns: &[String]) -> bool {
    let lower = rel_unix.to_lowercase();
    let filename = lower.rsplit('/').next().unwrap_or(&lower);
    for pat in patterns {
        let p = pat.to_lowercase();
        if let Some(suffix) = p.strip_prefix("**/") {
            if let Some(ext) = suffix.strip_prefix("*.") {
                if filename.ends_with(&format!(".{}", ext)) {
                    return true;
                }
            } else if let Some(prefix) = suffix.strip_suffix(".*") {
                if filename == prefix || filename.starts_with(&format!("{}.", prefix)) {
                    return true;
                }
            } else if lower == suffix || lower.ends_with(&format!("/{}", suffix)) || filename == suffix {
                return true;
            }
        } else if lower == p {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_blocks_traversal() {
        assert!(sanitize_relative_path("../secret.txt").is_err());
        assert!(sanitize_relative_path("a/../../b").is_err());
        assert!(sanitize_relative_path("/etc/passwd").is_err());
        assert_eq!(
            sanitize_relative_path("src/main.rs").unwrap(),
            PathBuf::from("src/main.rs")
        );
    }

    #[test]
    fn test_sensitive_file_blocking() {
        let patterns = vec![
            "**/.env".into(),
            "**/.env.*".into(),
            "**/*.key".into(),
            "**/.git/config".into(),
        ];
        assert!(is_blocked_path(".env", &patterns));
        assert!(is_blocked_path("backend/.env.production", &patterns));
        assert!(is_blocked_path("certs/server.key", &patterns));
        assert!(is_blocked_path(".git/config", &patterns));
        assert!(!is_blocked_path("src/main.rs", &patterns));
    }
}
