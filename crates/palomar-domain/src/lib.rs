//! Resource values and synchronous rules shared by Palomar application adapters.
//!
//! This crate has no HTTP, async runtime, filesystem, application-state, or UI dependency.
//! Callers supply time explicitly and own locking, atomic commits, persistence, and events.

pub mod accounts;
pub mod automation;
pub mod bsuid;
pub mod call_permissions;
pub mod calling;
pub mod calls;
pub mod coexistence;
pub mod commerce;
pub mod compliance;
pub mod error_codes;
pub mod flows;
pub mod marketing_preferences;
pub mod messages;
pub mod messaging_limits;
pub mod onboarding;
pub mod phone;
pub mod pricing;
pub mod sessions;
pub mod storage;
pub mod templates;
pub mod user_changes;
pub mod usernames;
pub mod validation;

pub mod welcome_sequences;
