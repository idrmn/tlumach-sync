use std::fmt;
use std::str::FromStr;

use crate::id::{FileHash, UserId};
use crate::parse_error::ParseError;
use crate::signing::Signature;

const SCHEME: &str = "Tlumach ";

/// Bump when ops or records change, so an older app is told to update instead of misreading.
pub const PROTOCOL: u32 = 2;

#[derive(Clone, Copy, Debug)]
pub struct Authorization {
    pub protocol: u32,
    pub user: UserId,
    pub unix_time: i64,
    pub body_hash: FileHash,
    pub signature: Signature,
}

impl fmt::Display for Authorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{SCHEME}protocol={}, user={}, time={}, body={}, signature={}",
            self.protocol, self.user.0, self.unix_time, self.body_hash, self.signature
        )
    }
}

impl FromStr for Authorization {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        let invalid = ParseError::new("Authorization header");
        let mut fields = text.strip_prefix(SCHEME).ok_or(invalid)?.split(", ");
        let mut field = |name: &str| {
            fields
                .next()
                .and_then(|field| field.strip_prefix(name))
                .and_then(|field| field.strip_prefix('='))
                .ok_or(invalid)
        };
        let protocol = field("protocol")?;
        let user = field("user")?;
        let unix_time = field("time")?;
        let body_hash = field("body")?;
        let signature = field("signature")?;
        if fields.next().is_some() || !user.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid);
        }
        Ok(Self {
            protocol: protocol.parse().map_err(|_| invalid)?,
            user: UserId(user.parse().map_err(|_| invalid)?),
            unix_time: unix_time.parse().map_err(|_| invalid)?,
            body_hash: body_hash.parse()?,
            signature: signature.parse()?,
        })
    }
}
