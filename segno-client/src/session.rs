//! Signing in and out (§3.1).

use std::thread;

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::{
    device::Device,
    http::{BadAddress, Code, Error, Http},
    library::{ApiVersions, Versions},
    secret::Secret,
};

/// What a sign-in gives. The app keeps the token in the desktop's password store, the rest in its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub address: String,
    pub token: Secret,
    pub server_id: String,
    pub server_name: String,
    pub user_id: String,
    pub user_name: String,
    /// This computer in Segno's device lists.
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SignInError {
    #[error("not a server address")]
    Address,
    #[error("wrong user name or password")]
    Credentials,
    /// Segno takes no sign-in from here for some minutes, also not with the right password.
    #[error("too many attempts")]
    TooManyAttempts,
    /// Something answers there, but it is not Segno.
    #[error("no Segno at this address")]
    NotSegno,
    /// It failed, and this app is too old for the Segno there (REQ-SES-09).
    #[error("the app is too old for this Segno")]
    AppTooOld,
    #[error("this Segno is too old for the app")]
    ServerTooOld,
    #[error(transparent)]
    Failed(Error),
}

impl From<BadAddress> for SignInError {
    fn from(_: BadAddress) -> Self {
        Self::Address
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedOut {
    /// Segno revoked the token, or did not know it any more.
    Revoked,
    /// Segno did not answer, so the token may still be valid there (REQ-SES-03).
    MayStillBeValid,
}

/// Runs signing in or out on a thread of its own, for an app whose event loop is not tokio's. `None` when that failed.
pub async fn apart<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Option<T> {
    let (done, wait) = oneshot::channel();
    let run = move || {
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
            // Whoever asked may be gone.
            let _ = done.send(runtime.block_on(work));
        }
    };
    thread::Builder::new().name("segno-session".into()).spawn(run).ok()?;
    wait.await.ok()
}

/// Exchanges user name and password for a device token. The password is used here once and kept nowhere.
pub async fn sign_in(
    address: &str,
    user: &str,
    password: &Secret,
    device: &Device,
) -> Result<Session, SignInError> {
    #[derive(Serialize)]
    struct Request<'a> {
        username: &'a str,
        password: &'a str,
        device: Id,
    }
    #[derive(Serialize)]
    struct Id {
        id: String,
    }
    #[derive(Deserialize)]
    struct Answer {
        token: String,
        user: Named,
        device: Named,
        server: Named,
    }
    #[derive(Deserialize)]
    struct Named {
        id: String,
        name: String,
    }

    let http = Http::new(address, device)?;
    // Check advertised apiVersions via unauthenticated GET /health BEFORE sending credentials or minting a token.
    match versions(&http).await {
        Versions::Fit => {}
        Versions::AppTooOld => return Err(SignInError::AppTooOld),
        Versions::ServerTooOld => return Err(SignInError::ServerTooOld),
    }
    let request =
        Request { username: user, password: password.reveal(), device: Id { id: device.install_id.clone() } };
    let mut answer: Result<Answer, Error> = http.post("auth/login", &request).await;
    if matches!(&answer, Err(Error::Refused { code: Code::InvalidRequest, .. })) {
        // Another account signed in here before and has that id.
        let device = Id { id: own_device_id(&device.install_id, user) };
        answer = http.post("auth/login", &Request { device, ..request }).await;
    }
    if let Err(
        Error::Unexpected(_)
        | Error::Refused { code: Code::InvalidRequest | Code::NotFound | Code::Other(_), .. },
    ) = &answer
    {
        match versions(&http).await {
            Versions::Fit => {}
            Versions::AppTooOld => return Err(SignInError::AppTooOld),
            Versions::ServerTooOld => return Err(SignInError::ServerTooOld),
        }
    }
    let answer = answer.map_err(|error| match error {
        Error::Unexpected(_) | Error::NotSegno => SignInError::NotSegno,
        Error::Refused { code: Code::Unauthorized, .. } => SignInError::Credentials,
        Error::Refused { code: Code::RateLimited, .. } => SignInError::TooManyAttempts,
        Error::Refused { code: Code::NotFound | Code::Other(_), .. } => SignInError::NotSegno,
        error => SignInError::Failed(error),
    })?;
    Ok(Session {
        address: http.address().into(),
        token: Secret::new(answer.token),
        server_id: answer.server.id,
        server_name: answer.server.name,
        user_id: answer.user.id,
        user_name: answer.user.name,
        device_id: answer.device.id,
    })
}

/// Without a token only `GET /health` answers (§3.6). A Segno that does not say its versions there fits.
async fn versions(http: &Http) -> Versions {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Health {
        #[serde(default)]
        api_versions: ApiVersions,
    }
    http.get::<Health>("health").await.map_or(Versions::Fit, |health| health.api_versions.versions())
}

/// Segno keeps a device id for one account only (§3.1). The first account on this computer has the install id itself.
/// Any other gets this one, and the same one when it signs in again.
fn own_device_id(install_id: &str, user: &str) -> String {
    // FNV-1a, because the result must never change between versions.
    let hash = user.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{install_id}-{hash:016x}")
}

/// Revokes the token of `http` at Segno. The app deletes its own copy whatever the answer is.
pub async fn sign_out(http: &Http) -> SignedOut {
    match http.post_empty("auth/logout").await {
        Ok(()) => SignedOut::Revoked,
        Err(error) if error.code() == Some(&Code::Unauthorized) => SignedOut::Revoked,
        Err(_) => SignedOut::MayStillBeValid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_other_account_has_its_own_device_id() {
        assert_eq!(own_device_id("i", "a"), "i-af63dc4c8601ec8c");
        assert_ne!(own_device_id("i", "alice"), own_device_id("i", "bob"));
    }
}
