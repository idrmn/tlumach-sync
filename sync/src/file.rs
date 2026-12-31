use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::id::FileHash;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileValue {
    pub original: FileHash,
    pub settings: FileSettings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSettings {
    pub filter: String,
    pub columns: Option<Value>,
    pub encoding: Option<String>,
    pub structure: Option<Value>,
}
