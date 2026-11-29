use nsh_core::prelude::*;

const SCHEMA: &str = include_str!("../../../../anser-plugins/blink1/schema.json");

/// USB lights attached to this computer. Server lights use the channel API.
#[module]
pub(crate) struct Blink1Light;

#[module]
impl Blink1Light {
    pub fn supported() -> bool {
        cfg!(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))
    }

    pub fn schema() -> String {
        SCHEMA.to_owned()
    }

    pub fn validate(config: String) -> Result<(), String> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        return desktop::settings(&config).map(|_| ());
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = config;
            Err("blink1_unsupported".into())
        }
    }

    pub async fn devices() -> Result<Vec<String>, String> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        return desktop::run(anser_blink1::devices).await;
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        Err("blink1_unsupported".into())
    }

    pub async fn play(config: String) -> Result<(), String> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            let settings = desktop::settings(&config)?;
            desktop::run(move || settings.play()).await
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = config;
            Err("blink1_unsupported".into())
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod desktop {
    use anser_blink1::{Error, Settings};
    use futures_channel::oneshot;

    pub(super) fn settings(raw: &str) -> Result<Settings, String> {
        let config = serde_json::from_str(raw).map_err(|_| "blink1_invalid_config")?;
        Settings::parse(&config).map_err(|error| error.to_string())
    }

    pub(super) async fn run<T: Send + 'static>(
        work: impl FnOnce() -> Result<T, Error> + Send + 'static,
    ) -> Result<T, String> {
        let (sender, receiver) = oneshot::channel();
        std::thread::Builder::new()
            .name("anser-blink1".into())
            .spawn(move || {
                let _ = sender.send(work());
            })
            .map_err(|_| "blink1_worker")?;
        receiver
            .await
            .map_err(|_| "blink1_worker")?
            .map_err(|error| error.code().into())
    }
}
