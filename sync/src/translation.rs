use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Display, EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Status {
    New,
    Translated,
    Fuzzy,
    Approved,
}

impl Status {
    #[must_use]
    pub fn is_done(self) -> bool {
        matches!(self, Self::Translated | Self::Approved)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextValue {
    pub target: Option<String>,
    pub status: Status,
    pub ignored_issues: Vec<String>,
    pub bulk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceValue {
    #[serde(flatten)]
    pub text: TextValue,
    pub alternative: bool,
    pub hidden: bool,
}
