//! What a KOOMPI Remote device remembers about others: pinned identity keys,
//! the address book and recent sessions, kept as small JSON files.
//!
//! Shared by the desktop app and `kr-mobile`, so key pinning and the rules for
//! addresses exist once. Everything except [`store`] is a pure function over
//! the data.

pub mod address;
pub mod contacts;
pub mod known_keys;
pub mod peers;
pub mod recent;
pub mod store;
