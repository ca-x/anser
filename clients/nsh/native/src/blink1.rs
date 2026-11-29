use nsh_core::prelude::*;

const SCHEMA: &str = include_str!("../../../../anser-plugins/blink1/schema.json");

/// USB lights attached to this computer. Server lights use the channel API.
#[module]
pub(crate) struct Blink1Light;

#[module]
impl Blink1Light {
    /// Reports whether this native host provides USB HID access.
    pub fn supported() -> bool {
        cfg!(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))
    }

    /// Returns the shared form schema for the light on this computer.
    pub fn schema() -> String {
        SCHEMA.to_owned()
    }

    /// Returns a safe validation message for an invalid draft without opening a device.
    pub fn validation_error(config: String) -> Option<String> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        return desktop::settings(&config).err();
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = config;
            Some("blink1_unsupported".into())
        }
    }

    /// Lists the serial numbers of locally attached lights off the UI thread.
    pub async fn devices() -> Result<Vec<String>, String> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        return desktop::run(anser_blink1::devices).await;
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        Err("blink1_unsupported".into())
    }

    /// Plays a validated effect on the selected local light and resolves at completion.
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
        Settings::parse(&config).map_err(|error| format!("{}: {error}", error.code()))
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
            .map_err(|error| format!("{}: {error}", error.code()))
    }
}
