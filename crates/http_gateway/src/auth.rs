//! Bearer authentication (M4): header parsing and key fingerprinting.
//!
//! The registry (`Gateway`) stores SHA-256 *fingerprints* of client keys,
//! never the keys themselves. At request time we fingerprint the Bearer
//! token ([`hash_key`]) and look it up in constant time
//! (`Gateway::lookup_client`) so that which fingerprints are registered
//! never leaks into timing.
//!
//! Every failure shape — missing header, wrong scheme, malformed token,
//! unknown fingerprint — is indistinguishable at this level: the
//! functions return `None` / `None`-lookup, and the router answers with
//! one identical `401 unauthorized`.

use axum::{
    async_trait,
    extract::FromRequestParts,
    http::{HeaderMap, HeaderName, request::Parts},
};
use sha2::{Digest, Sha256};
use tower_http::request_id::RequestId;

use crate::{ClientIdentity, Gateway, error::ApiError};

/// Fingerprint a plaintext Bearer key: SHA-256 → lowercase hex (64 chars).
///
/// This is what config `keys_sha256` entries must contain, and what we
/// compare against the registry. `hex::encode` is always lowercase —
/// that canonical form is enforced by `Gateway::new`.
pub fn hash_key(plain: &str) -> String {
    hex::encode(Sha256::digest(plain.as_bytes()))
}

/// Extract the Bearer token from the `Authorization` header.
///
/// Returns `None` for every malformed shape: missing header, non-UTF-8
/// value, wrong scheme, empty token, multiple tokens, or unprintable
/// characters. The caller collapses all of them into the same 401.
pub fn parse_bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers
        .get(HeaderName::from_static("authorization"))?
        .to_str()
        .ok()?;
    // `Authorization: Bearer <token>` — exactly one space after the
    // case-sensitive scheme (RFC 9110, RFC 6750).
    let (scheme, token) = value.split_once(' ')?;
    if scheme == "Bearer" && valid_bearer_token(token) {
        Some(token.to_string())
    } else {
        None
    }
}

/// A Bearer token is one or more printable, non-space ASCII characters
/// (RFC 6750 §2.1).
fn valid_bearer_token(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|b| matches!(b, 0x21..=0x7e))
}

/// Extractor (M4b): authenticate the request; hands the handler the
/// matched [`ClientIdentity`].
///
/// Default deny: a handler that *doesn't* take this argument never
/// learns who called it. The one rejection is `401 unauthorized` with
/// the `request_id` attached (§7.3) — identical for every failure
/// mode: missing header, malformed header, unknown key, and disabled
/// client (disabled keys are not in the registry at all).
///
/// `FromRequestParts` (not `FromRequest`) because it only needs request
/// *metadata*: the `Authorization` header (`parts.headers`) and the
/// registry (`state`); the body is untouched.
pub struct AuthedClient(pub ClientIdentity);

#[async_trait]
impl FromRequestParts<Gateway> for AuthedClient {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Gateway,
    ) -> Result<Self, Self::Rejection> {
        // 1. Parse the Bearer token. Every malformed shape (and a missing
        //    header) collapses to `None` — same 401 as a wrong key.
        let key = parse_bearer(&parts.headers)
            .ok_or_else(|| reject(parts, "missing or invalid credentials"))?;

        // 2. Fingerprint it (SHA-256 → lowercase hex) and do the
        //    constant-time registry lookup; a miss is the same 401.
        let digest = hash_key(&key);
        let client = state
            .lookup_client(&digest)
            .cloned()
            .ok_or_else(|| reject(parts, "missing or invalid credentials"))?;

        Ok(AuthedClient(client))
    }
}

/// The single 401 body for every auth failure, with the request id
/// attached the same way `not_found_handler` does.
fn reject(parts: &Parts, message: &str) -> ApiError {
    let err = ApiError::unauthorized(message);
    match parts.extensions.get::<RequestId>() {
        Some(id) => err.with_request_id(id.header_value().to_str().unwrap_or("unknown")),
        None => err,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_authorization(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("authorization"),
            value.parse().unwrap(),
        );
        headers
    }

    #[test]
    fn hash_key_matches_known_vector() {
        // SHA-256 of "abc" is a well-known test vector.
        assert_eq!(
            hash_key("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash_key("abc").len(), 64);
    }

    #[test]
    fn parse_bearer_accepts_well_formed_header() {
        let headers = with_authorization("Bearer a-_./09Zx");
        assert_eq!(parse_bearer(&headers).as_deref(), Some("a-_./09Zx"));
    }

    #[test]
    fn parse_bearer_rejects_every_malformed_shape() {
        // Missing header.
        assert!(parse_bearer(&HeaderMap::new()).is_none());
        for bad in [
            "Basic abc",    // wrong scheme
            "bearer abc",   // scheme is case-sensitive
            "BEARER abc",   // ditto
            "Bearer",       // no token
            "Bearer ",      // empty token
            "Bearer  abc",  // double space
            "Bearer a b",   // two tokens
            "Bearer abc ",  // trailing junk
            "Bearer héllo", // non-ASCII
        ] {
            assert!(
                parse_bearer(&with_authorization(bad)).is_none(),
                "expected rejection: {bad:?}"
            );
        }
    }

    #[test]
    fn bearer_token_char_rules() {
        assert!(valid_bearer_token("abc"));
        assert!(!valid_bearer_token(""));
        assert!(!valid_bearer_token("a b"));
        assert!(!valid_bearer_token("a\x01b")); // control char
        assert!(!valid_bearer_token("héllo")); // non-ASCII UTF-8 bytes
    }
}
