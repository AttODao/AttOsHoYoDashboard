//! HoYoLAB linkage application policy, separate from upstream HTTP protocol.
pub(super) mod credentials;
pub(super) mod gateway;
pub(super) mod health;
pub(super) mod login;
pub(super) mod operations;
pub(super) mod rekey;
pub(super) mod renewal;
pub(super) mod store;
#[cfg(test)]
pub(super) mod test_support;
mod verification;
#[cfg(test)]
mod verification_tests;
