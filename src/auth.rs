use crate::config::TokenConfig;
use axum::http::HeaderMap;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constant_time_eq() {
        assert!(constant_time_eq(b"secret123", b"secret123"));
        assert!(!constant_time_eq(b"secret123", b"secret124"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }
}
