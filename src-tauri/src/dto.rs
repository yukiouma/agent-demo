//! The wire contract with the axum server.
//!
//! The types live in the server crate so both sides compile against the same
//! definitions rather than against copies that can drift apart.

pub use server::dto::*;
