//! AHD's own HoYoverse login: the owner's email and password go to HoYoverse once, the
//! owner solves a CAPTCHA or enters an emailed code when HoYoverse asks, and the `stoken`
//! the login returns becomes the link's renewal credentials (`renewal.rs`). Attempts live
//! only in memory; nothing but the verified result is stored.
mod attempts;
mod binding;
mod flow;
pub(in crate::dashboard) mod gateway;
mod limits;
pub(in crate::dashboard) mod outcome;
pub(in crate::dashboard) mod service;
#[cfg(test)]
pub(in crate::dashboard) mod test_support;
