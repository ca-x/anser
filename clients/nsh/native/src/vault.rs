use nsh_core::prelude::*;

/// Only session tokens are stored here, never account passwords or pairing codes.
#[module]
pub(crate) struct SessionVault;

#[module]
impl SessionVault {
    /// Returns the saved session, or an empty string when the entry is absent.
    pub async fn load(slot: String) -> Result<String, String> {
        access(slot, None).await
    }

    /// An empty value forgets the entry.
    pub async fn save(slot: String, value: String) -> Result<String, String> {
        access(slot, Some(value)).await
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "android",
    target_os = "ios"
))]
async fn access(slot: String, value: Option<String>) -> Result<String, String> {
    const ERROR: &str = "session_vault_unavailable";
    if slot.len() != 36 || !slot.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err(ERROR.into());
    }
    let (send, recv) = futures_channel::oneshot::channel();
    std::thread::Builder::new()
        .name("anser-vault".into())
        .spawn(move || {
            let result = (|| -> Result<String, String> {
                #[cfg(target_os = "android")]
                {
                    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                    if !*READY.get_or_init(|| {
                        android_keyring::set_android_keyring_credential_builder().is_ok()
                    }) {
                        return Err(ERROR.into());
                    }
                }
                let entry =
                    keyring::Entry::new("io.github.cax.anser.session", &slot).map_err(|_| ERROR)?;
                let result = match value {
                    None => entry.get_password(),
                    Some(s) if s.is_empty() => entry.delete_credential().map(|_| String::new()),
                    Some(s) => {
                        return entry
                            .set_password(&s)
                            .map(|_| String::new())
                            .map_err(|_| ERROR.into());
                    }
                };
                match result {
                    Ok(text) => Ok(text),
                    Err(keyring::Error::NoEntry) => Ok(String::new()),
                    Err(_) => Err(ERROR.into()),
                }
            })();
            let _ = send.send(result);
        })
        .map_err(|_| ERROR)?;
    recv.await.map_err(|_| ERROR)?
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "android",
    target_os = "ios"
)))]
async fn access(_: String, _: Option<String>) -> Result<String, String> {
    Err("session_vault_unavailable".into())
}
