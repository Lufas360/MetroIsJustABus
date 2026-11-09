//! Shared authentication: session tokens, device-key verification and the authorization
//! layer (AUTH-003, AUTH-008, AUTH-017). Contract: `contracts::auth`.

pub mod device_cache;
pub mod layer;
pub mod session;

pub use device_cache::{DeviceKeyCache, DeviceKeyVerifier, VerifyError};
pub use layer::{
    AuthState, Caller, PrincipalExt, PrincipalResolver, SignatureResolver, Unavailable, authorize,
};
pub use session::{AuthError, SessionVerifier, issue_session};
