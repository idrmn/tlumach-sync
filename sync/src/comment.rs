use serde::{Deserialize, Serialize};

use crate::id::UserId;
use crate::place::Place;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentValue {
    pub place: Place,
    pub text: String,
    pub mentions: Vec<UserId>,
}
