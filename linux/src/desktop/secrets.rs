//! The device token in the desktop's password store (REQ-SES-02).

use oo7::Keyring;
use segno_client::secret::Secret;

use crate::{names, settings::Account};

/// The password store is missing, locked and not unlocked, or refused.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct Failed(#[from] oo7::Error);

fn attributes(account: &Account) -> [(&'static str, String); 3] {
    [
        ("application", names::APP_ID.to_owned()),
        ("server", account.server_id.clone()),
        ("user", account.user_id.clone()),
    ]
}

async fn open() -> Result<Keyring, Failed> {
    let store = Keyring::new().await?;
    store.unlock().await?;
    Ok(store)
}

pub async fn save(account: &Account, token: &Secret) -> Result<(), Failed> {
    let label = format!("{}: {} at {}", names::APP_NAME, account.user_name, account.server_name);
    Ok(open().await?.create_item(&label, &attributes(account), token.reveal(), true).await?)
}

pub async fn load(account: &Account) -> Result<Option<Secret>, Failed> {
    let Some(item) = open().await?.search_items(&attributes(account)).await?.into_iter().next() else {
        return Ok(None);
    };
    let secret = item.secret().await?;
    Ok(String::from_utf8(secret.as_bytes().to_vec()).ok().map(Secret::new))
}

pub async fn delete(account: &Account) -> Result<(), Failed> {
    Ok(open().await?.delete(&attributes(account)).await?)
}
