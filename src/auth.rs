use crate::config::TokenConfig;
use axum::http::HeaderMap;

/// Poll the agent event bus (`GET /api/agent/events`).
pub const SCOPE_AGENT_READ: &str = "agent:read";
/// Post user messages and append agent events (`POST /api/agent/messages`, `POST /api/agent/events`).
/// Also grants [`SCOPE_AGENT_READ`].
pub const SCOPE_AGENT_WRITE: &str = "agent:write";

pub const AGENT_READ_REQUIRED: &str = "Agent event reads require the agent:read scope";
pub const AGENT_WRITE_REQUIRED: &str = "Agent event writes require the agent:write scope";

const KNOWN_SCOPES: &[&str] = &[SCOPE_AGENT_READ, SCOPE_AGENT_WRITE];

/// Constant-time byte slice equality check to prevent timing attacks on Bearer tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Extract Bearer token from Authorization header and match against configured tokens.
pub fn authenticate<'a>(headers: &HeaderMap, tokens: &'a [TokenConfig]) -> Option<&'a TokenConfig> {
    let raw = headers.get("authorization")?.to_str().ok()?;
    let provided = raw.strip_prefix("Bearer ")?.trim();
    if provided.is_empty() {
        return None;
    }
    tokens
        .iter()
        .find(|t| constant_time_eq(provided.as_bytes(), t.secret.as_bytes()))
}

fn declared_scopes(token: &TokenConfig) -> Vec<&str> {
    token
        .scopes
        .iter()
        .map(|scope| scope.trim())
        .filter(|scope| !scope.is_empty())
        .collect()
}

/// Tokens with no declared scopes keep legacy read-write access to the agent bus.
fn legacy_agent_access(token: &TokenConfig) -> bool {
    declared_scopes(token).is_empty()
}

fn has_scope(token: &TokenConfig, expected: &str) -> bool {
    declared_scopes(token)
        .iter()
        .any(|scope| *scope == expected)
}

pub fn allows_agent_read(token: &TokenConfig) -> bool {
    legacy_agent_access(token)
        || has_scope(token, SCOPE_AGENT_READ)
        || has_scope(token, SCOPE_AGENT_WRITE)
}

pub fn allows_agent_write(token: &TokenConfig) -> bool {
    legacy_agent_access(token) || has_scope(token, SCOPE_AGENT_WRITE)
}

/// Reject blank or unknown scopes so a typo cannot silently change bus access.
pub fn validate_token_scopes(token: &TokenConfig) -> Result<(), String> {
    for scope in &token.scopes {
        let scope = scope.trim();
        if scope.is_empty() || !KNOWN_SCOPES.contains(&scope) {
            return Err(format!(
                "Token '{}' has unknown scope '{}'. Supported scopes: {}",
                token.id,
                scope,
                KNOWN_SCOPES.join(", ")
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constant_time_eq() {
        assert!(constant_time_eq(b"secret123", b"secret123"));
        assert!(!constant_time_eq(b"secret123", b"secret124"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }

    fn token_with_scopes(scopes: &[&str]) -> TokenConfig {
        TokenConfig {
            id: "token".into(),
            name: "Token".into(),
            secret: "0123456789abcdef".into(),
            scopes: scopes.iter().map(|scope| (*scope).to_string()).collect(),
            roots: vec![],
            allow_exec: false,
            exec_timeout_secs: 60,
            exec_allowlist: vec![],
        }
    }

    #[test]
    fn omitted_scopes_stay_read_write() {
        let token = token_with_scopes(&[]);
        assert!(allows_agent_read(&token));
        assert!(allows_agent_write(&token));
    }

    #[test]
    fn read_scope_cannot_write_and_write_scope_can_read() {
        let read_only = token_with_scopes(&[SCOPE_AGENT_READ]);
        assert!(allows_agent_read(&read_only));
        assert!(!allows_agent_write(&read_only));

        let write = token_with_scopes(&[SCOPE_AGENT_WRITE]);
        assert!(allows_agent_read(&write));
        assert!(allows_agent_write(&write));

        let both = token_with_scopes(&[SCOPE_AGENT_READ, SCOPE_AGENT_WRITE]);
        assert!(allows_agent_read(&both));
        assert!(allows_agent_write(&both));
    }

    #[test]
    fn unknown_scope_grants_no_agent_access_and_fails_validation() {
        let token = token_with_scopes(&["files:read"]);
        assert!(!allows_agent_read(&token));
        assert!(!allows_agent_write(&token));
        let err = validate_token_scopes(&token).unwrap_err();
        assert!(err.contains("unknown scope"));
        assert!(validate_token_scopes(&token_with_scopes(&[SCOPE_AGENT_READ])).is_ok());
    }
}
