use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use strum::{Display, EnumDiscriminants, EnumString};

use crate::comment::CommentValue;
use crate::file::FileValue;
use crate::id::{Id, UserId};
use crate::place::{Place, TextKey};
use crate::term::Term;
use crate::timestamp::Timestamp;
use crate::translation::{PlaceValue, TextValue};

pub const PAGE: usize = 5000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(flatten)]
    pub entry: Entry,
    pub author: UserId,
    pub at: Timestamp,
    pub rev: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, EnumDiscriminants)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[strum_discriminants(
    name(Kind),
    derive(Hash, Serialize, Deserialize, Display, EnumString),
    serde(rename_all = "snake_case"),
    strum(serialize_all = "snake_case")
)]
pub enum Entry {
    File {
        key: String,
        value: Option<FileValue>,
    },
    Text {
        key: TextKey,
        value: Option<TextValue>,
    },
    Place {
        key: Place,
        value: Option<PlaceValue>,
    },
    Term {
        key: Id,
        value: Option<Term>,
    },
    Comment {
        key: Id,
        value: Option<CommentValue>,
    },
    Thread {
        key: Place,
        value: Option<Id>,
    },
    Setting {
        key: String,
        value: Option<Value>,
    },
    Word {
        key: String,
        value: Option<WordValue>,
    },
    Rule {
        key: String,
        value: Option<RuleValue>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordValue {
    Present,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleValue {
    Off,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Answer {
    Taken {
        rev: u64,
        author: UserId,
        at: Timestamp,
    },
    PullFirst,
    Refused {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Columns {
    pub kind: Kind,
    pub key: String,
    pub value: Option<String>,
}

impl Record {
    #[must_use]
    pub fn goes_over(&self, other: &Record) -> bool {
        self.entry.kind() != Kind::File && self.at > other.at
    }

    #[must_use]
    pub fn stays_over(&self, theirs: &Record, me: UserId) -> bool {
        let is_my_earlier = theirs.author == me && theirs.at <= self.at;
        is_my_earlier || self.goes_over(theirs)
    }
}

impl Entry {
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.into()
    }

    #[must_use]
    pub fn translation(&self) -> Option<&TextValue> {
        match self {
            Self::Text { value, .. } => value.as_ref(),
            Self::Place { value, .. } => value.as_ref().map(|value| &value.text),
            _ => None,
        }
    }

    pub fn to_columns(&self) -> serde_json::Result<Columns> {
        let mut fields = serde_json::to_value(self)?;
        let value = fields["value"].take();
        Ok(Columns {
            kind: self.kind(),
            key: serde_json::from_value(fields["key"].take())?,
            value: (!value.is_null()).then(|| value.to_string()),
        })
    }

    pub fn from_columns(columns: &Columns) -> serde_json::Result<Self> {
        let value: Option<Value> = columns
            .value
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?;
        serde_json::from_value(json!({
            "kind": columns.kind,
            "key": columns.key,
            "value": value,
        }))
    }
}
