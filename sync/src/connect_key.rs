use std::str::FromStr;

use crate::base64url;
use crate::id::UserId;
use crate::parse_error::ParseError;
use crate::signing::UserKey;

#[derive(Clone, Debug)]
pub struct ConnectKey {
    pub host: String,
    pub user: UserId,
    pub key: UserKey,
}

impl ConnectKey {
    pub const SCHEME: &str = "tlumach://";

    #[must_use]
    pub fn to_secret_line(&self) -> String {
        format!(
            "{}{}/{}.{}",
            Self::SCHEME,
            self.host,
            self.user.0,
            base64url::encode(&self.key.0)
        )
    }
}

impl FromStr for ConnectKey {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        let invalid = ParseError::new("connect key");
        let (host, credentials) = text
            .strip_prefix(Self::SCHEME)
            .and_then(|rest| rest.split_once('/'))
            .ok_or(invalid)?;
        let (user, secret) = credentials.split_once('.').ok_or(invalid)?;
        if !is_host(host) || !user.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid);
        }
        Ok(Self {
            host: host.to_owned(),
            user: UserId(user.parse().map_err(|_| invalid)?),
            key: UserKey(base64url::decode(secret).ok_or(invalid)?),
        })
    }
}

#[must_use]
pub fn is_host(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}
