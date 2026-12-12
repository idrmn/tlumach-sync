use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Term {
    pub text: String,
    pub part_of_speech: Option<String>,
    pub note: Option<String>,
    pub variants: Vec<TermVariant>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermVariant {
    pub text: String,
    pub gender: Option<String>,
    pub note: Option<String>,
    pub forbidden: bool,
    pub forms: Vec<String>,
}
