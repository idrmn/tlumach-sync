use axum::extract::Path;
use axum::extract::rejection::PathRejection;
use serde::Deserialize;
use tlumach_sync::{ProjectId, UserId};

pub type IdPath = Result<Path<Rowid>, PathRejection>;

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "u64")]
pub struct Rowid(pub u64);

impl TryFrom<u64> for Rowid {
    type Error = &'static str;

    fn try_from(number: u64) -> Result<Self, Self::Error> {
        if i64::try_from(number).is_ok() {
            Ok(Self(number))
        } else {
            Err("the number is above the largest id")
        }
    }
}

impl Rowid {
    pub fn project(self) -> ProjectId {
        ProjectId(self.0)
    }

    pub fn user(self) -> UserId {
        UserId(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_number_sqlite_cannot_hold() {
        let largest: Rowid = serde_json::from_str("9223372036854775807").unwrap();
        assert_eq!(largest.0, i64::MAX.cast_unsigned());
        assert!(serde_json::from_str::<Rowid>("9223372036854775808").is_err());
    }
}
