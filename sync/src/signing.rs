use std::error::Error;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha384;

use crate::base64url;
use crate::id::{FileHash, UserId};
use crate::parse_error::ParseError;

type HmacSha384 = Hmac<Sha384>;

const USER_KEY_LABEL: &[u8] = b"tlumach user key v1\0";
const REQUEST_LABEL: &str = "tlumach request v1";

pub const TIME_WINDOW: Duration = Duration::from_secs(60);
pub const HMAC_BYTES: usize = 48;

#[derive(Clone)]
pub struct ServerSecret(pub [u8; HMAC_BYTES]);

impl fmt::Debug for ServerSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServerSecret(..)")
    }
}

#[derive(Clone)]
pub struct UserKey(pub(crate) [u8; HMAC_BYTES]);

impl fmt::Debug for UserKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UserKey(..)")
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Signature(pub [u8; HMAC_BYTES]);

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&base64url::encode(&self.0))
    }
}

impl FromStr for Signature {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        base64url::decode(text)
            .map(Self)
            .ok_or(ParseError::new("signature"))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HttpRequest<'request> {
    pub method: &'request str,
    pub path_and_query: &'request str,
    pub unix_time: i64,
    pub body_hash: FileHash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    OutsideWindow,
    BadSignature,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OutsideWindow => "the request's time is outside the allowed window",
            Self::BadSignature => "the request's signature does not match",
        })
    }
}

impl Error for VerifyError {}

#[must_use]
pub fn user_key(server: &ServerSecret, user: UserId, key_version: u32) -> UserKey {
    let mut mac = hmac(&server.0);
    mac.update(USER_KEY_LABEL);
    mac.update(&user.0.to_be_bytes());
    mac.update(&key_version.to_be_bytes());
    UserKey(mac.finalize().into_bytes().into())
}

#[must_use]
pub fn sign(key: &UserKey, request: &HttpRequest<'_>) -> Signature {
    Signature(request_mac(key, request).finalize().into_bytes().into())
}

/// # Errors
///
/// `OutsideWindow` or `BadSignature`.
pub fn verify(
    key: &UserKey,
    request: &HttpRequest<'_>,
    signature: &Signature,
    now: i64,
) -> Result<(), VerifyError> {
    if request.unix_time.abs_diff(now) > TIME_WINDOW.as_secs() {
        return Err(VerifyError::OutsideWindow);
    }
    request_mac(key, request)
        .verify_slice(&signature.0)
        .map_err(|_| VerifyError::BadSignature)
}

fn canonical(request: &HttpRequest<'_>) -> String {
    format!(
        "{REQUEST_LABEL}\n{}\n{}\n{}\n{}",
        request.method, request.path_and_query, request.unix_time, request.body_hash
    )
}

fn request_mac(key: &UserKey, request: &HttpRequest<'_>) -> HmacSha384 {
    let mut mac = hmac(&key.0);
    mac.update(canonical(request).as_bytes());
    mac
}

fn hmac(key: &[u8; HMAC_BYTES]) -> HmacSha384 {
    HmacSha384::new_from_slice(key).expect("HMAC takes a key of any length")
}
