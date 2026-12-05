//! HoYoLAB game configuration, response models, and API client.

pub mod challenge;
mod client;
mod error;
pub mod game;
pub mod models;

pub use client::{
    HoyolabClient, RecordAccount,
    login::{
        ActionTicket, Captcha, CaptchaResult, EmailAnswer, EncryptedLogin, LoginAnswer,
        LoginClient, LoginProof, LoginTokens,
    },
    redemption::{RedemptionAnswer, RedemptionClient, RedemptionReply, RedemptionRequest},
    renewal::{RenewalCredentials, RenewedTokens, TokenRenewalClient, stoken_rejected},
};
pub use error::{Error, Result};
