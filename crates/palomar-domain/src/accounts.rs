//! Immutable ownership identities; application adapters own provisioning and removal.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Business {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Waba {
    pub id: String,
    pub business_id: String,
    pub name: String,
    pub catalog_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub id: String,
    pub business_id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhoneNumber {
    pub waba_id: String,
    pub id: String,
    #[serde(rename = "display_phone_number")]
    pub display_number: String,
    pub verified_name: String,
}
