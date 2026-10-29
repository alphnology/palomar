//! Simulator identities are independent of connections and delivery scheduling.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub wa_id: String,
    pub name: String,
    pub online: bool,
}
