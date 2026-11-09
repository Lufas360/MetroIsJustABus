//! Session tokens: HS256 JWTs issued by `core-api` and verified by signature alone in every
//! other service (AUTH-003). Time is passed in as unix seconds so expiry is testable.

use contracts::auth::{
    AUTH_CONTRACT_VERSION, Role, SESSION_ISSUER, SESSION_LIFETIME_SECONDS, SessionClaims,
};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use uuid::Uuid;

/// Shortest accepted `AUTH_SESSION_SECRET`.
pub const MIN_SECRET_BYTES: usize = 32;
/// Clock skew accepted after `exp`.
pub const LEEWAY_SECONDS: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    /// The secret is shorter than [`MIN_SECRET_BYTES`].
    SecretTooShort,
    /// The token could not be signed.
    Sign,
    /// Any reason a token is not acceptable; callers answer one `401` for all of them.
    InvalidToken,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SecretTooShort => "session secret must be at least 32 bytes",
            Self::Sign => "session token could not be signed",
            Self::InvalidToken => "invalid session token",
        })
    }
}

impl std::error::Error for AuthError {}

/// Signs a session for `account_id` valid for [`SESSION_LIFETIME_SECONDS`] from `now`.
pub fn issue_session(
    secret: &[u8],
    account_id: Uuid,
    role: Role,
    now: u64,
) -> Result<String, AuthError> {
    if secret.len() < MIN_SECRET_BYTES {
        return Err(AuthError::SecretTooShort);
    }
    let claims = SessionClaims {
        iss: SESSION_ISSUER.to_owned(),
        sub: account_id,
        role,
        iat: now,
        exp: now + SESSION_LIFETIME_SECONDS,
        ver: AUTH_CONTRACT_VERSION,
    };
    jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret),
    )
    .map_err(|_| AuthError::Sign)
}

/// Verifies signature, expiry, issuer and claim shape; HS256 only.
#[derive(Clone)]
pub struct SessionVerifier {
    key: DecodingKey,
    validation: Validation,
}

impl SessionVerifier {
    /// Rejects secrets shorter than [`MIN_SECRET_BYTES`].
    pub fn new(secret: &[u8]) -> Result<Self, AuthError> {
        if secret.len() < MIN_SECRET_BYTES {
            return Err(AuthError::SecretTooShort);
        }
        // Expiry and issuer are checked in `verify` against the injected clock; the library
        // only checks the signature and that the algorithm is HS256 (so `none` and the
        // other algorithms fail).
        let mut validation = Validation::new(Algorithm::HS256);
        validation.required_spec_claims.clear();
        validation.validate_exp = false;
        validation.validate_nbf = false;
        validation.validate_aud = false;
        Ok(Self {
            key: DecodingKey::from_secret(secret),
            validation,
        })
    }

    pub fn verify(&self, token: &str, now: u64) -> Result<SessionClaims, AuthError> {
        let claims = jsonwebtoken::decode::<SessionClaims>(token, &self.key, &self.validation)
            .map_err(|_| AuthError::InvalidToken)?
            .claims;
        if claims.iss != SESSION_ISSUER || now > claims.exp.saturating_add(LEEWAY_SECONDS) {
            return Err(AuthError::InvalidToken);
        }
        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    use serde_json::{Value, json};

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";
    const NOW: u64 = 1_700_000_000;

    fn id() -> Uuid {
        Uuid::parse_str("6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11").unwrap()
    }

    fn verifier() -> SessionVerifier {
        SessionVerifier::new(SECRET).unwrap()
    }

    fn sign(claims: &Value, secret: &[u8]) -> String {
        jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            claims,
            &EncodingKey::from_secret(secret),
        )
        .unwrap()
    }

    fn claims(role: Value, iss: &str, exp: u64) -> Value {
        json!({"iss": iss, "sub": id(), "role": role, "iat": NOW, "exp": exp, "ver": 1})
    }

    #[test]
    fn valid_token_round_trips() {
        let token = issue_session(SECRET, id(), Role::Admin, NOW).unwrap();
        let got = verifier().verify(&token, NOW + 1).unwrap();
        assert_eq!(got.sub, id());
        assert_eq!(got.role, Role::Admin);
        assert_eq!(got.iss, "metro-core");
        assert_eq!(got.exp, NOW + 3600);
        assert_eq!(got.ver, 1);
    }

    #[test]
    fn expiry_has_thirty_seconds_of_leeway() {
        let token = issue_session(SECRET, id(), Role::Passenger, NOW).unwrap();
        let exp = NOW + 3600;
        assert!(verifier().verify(&token, exp).is_ok());
        assert!(verifier().verify(&token, exp + 29).is_ok());
        assert!(verifier().verify(&token, exp + 30).is_ok());
        assert_eq!(
            verifier().verify(&token, exp + 31),
            Err(AuthError::InvalidToken)
        );
    }

    #[test]
    fn tampered_payload_is_rejected() {
        let token = issue_session(SECRET, id(), Role::Passenger, NOW).unwrap();
        let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
        let mut payload: Value = serde_json::from_slice(&B64.decode(&parts[1]).unwrap()).unwrap();
        payload["role"] = json!("admin");
        parts[1] = B64.encode(serde_json::to_vec(&payload).unwrap());
        assert_eq!(
            verifier().verify(&parts.join("."), NOW),
            Err(AuthError::InvalidToken)
        );
    }

    #[test]
    fn wrong_secret_is_rejected() {
        let other = b"ffffffffffffffffffffffffffffffff";
        let token = issue_session(other, id(), Role::Admin, NOW).unwrap();
        assert_eq!(verifier().verify(&token, NOW), Err(AuthError::InvalidToken));
    }

    #[test]
    fn alg_none_is_rejected() {
        let header = B64.encode(br#"{"alg":"none","typ":"JWT"}"#);
        let body = claims(json!("admin"), "metro-core", NOW + 3600);
        let payload = B64.encode(serde_json::to_vec(&body).unwrap());
        for token in [
            format!("{header}.{payload}."),
            format!("{header}.{payload}"),
        ] {
            assert_eq!(verifier().verify(&token, NOW), Err(AuthError::InvalidToken));
        }
    }

    #[test]
    fn other_hmac_algorithms_are_rejected() {
        let token = jsonwebtoken::encode(
            &Header::new(Algorithm::HS512),
            &claims(json!("admin"), "metro-core", NOW + 3600),
            &EncodingKey::from_secret(SECRET),
        )
        .unwrap();
        assert_eq!(verifier().verify(&token, NOW), Err(AuthError::InvalidToken));
    }

    #[test]
    fn wrong_issuer_is_rejected() {
        let token = sign(&claims(json!("admin"), "someone-else", NOW + 3600), SECRET);
        assert_eq!(verifier().verify(&token, NOW), Err(AuthError::InvalidToken));
    }

    #[test]
    fn unknown_role_including_device_is_rejected() {
        for role in ["device", "root", ""] {
            let token = sign(&claims(json!(role), "metro-core", NOW + 3600), SECRET);
            assert_eq!(
                verifier().verify(&token, NOW),
                Err(AuthError::InvalidToken),
                "{role}"
            );
        }
    }

    #[test]
    fn missing_claims_are_rejected() {
        for missing in ["iss", "sub", "role", "iat", "exp", "ver"] {
            let mut value = claims(json!("admin"), "metro-core", NOW + 3600);
            value.as_object_mut().unwrap().remove(missing);
            let token = sign(&value, SECRET);
            assert_eq!(
                verifier().verify(&token, NOW),
                Err(AuthError::InvalidToken),
                "{missing}"
            );
        }
    }

    #[test]
    fn garbage_is_rejected_without_panicking() {
        let long = "x".repeat(100_000);
        for token in ["", ".", "..", "a.b.c", "not a token", "\u{0}\u{1}", &long] {
            assert_eq!(verifier().verify(token, NOW), Err(AuthError::InvalidToken));
        }
    }

    #[test]
    fn short_secrets_are_refused() {
        assert_eq!(
            SessionVerifier::new(&[b'a'; 31]).err(),
            Some(AuthError::SecretTooShort)
        );
        assert!(SessionVerifier::new(&[b'a'; 32]).is_ok());
        assert_eq!(
            issue_session(&[b'a'; 31], id(), Role::Admin, NOW),
            Err(AuthError::SecretTooShort)
        );
    }
}
