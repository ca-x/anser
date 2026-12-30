//! Offline speech prompts. Only the explicit administrator download action uses the network.
use std::path::PathBuf;
pub mod voices;

use anser_channel_http::{config, plain_body};
use anser_core::{
    Message,
    api::{DEFAULT_AUDIO_RETENTION_DAYS, MAX_AUDIO_RETENTION_DAYS, audio_retention_ms},
};
use anser_plugin_api::{
    ConfigEditor, ContentTransformService, MAX_TRANSFORM_ARTIFACT_BYTES, Plugin, PluginFuture,
    PluginManifest, PluginService, SendError, TransformArtifact, TransformOutput,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chelys_mp3::{ChannelMode, Encoder, Rate};
use neutts_mini_1::{
    Runtime, SAMPLE_RATE,
    download::{Downloader, FileStatus, Source},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

// NeuTTS 2.0.1 stock catalog. Keep the manifest static even without native files.
const VOICES: &[(&str, &str, &str)] = &[
    ("mei", "Chinese · female", "中文 · 女声"),
    ("wei", "Chinese · male", "中文 · 男声"),
    ("hao", "Chinese · male", "中文 · 男声"),
    ("amelia", "English · female", "英语 · 女声"),
    ("oscar", "English · male", "英语 · 男声"),
    ("haruka", "Japanese · female", "日语 · 女声"),
    ("kenji", "Japanese · male", "日语 · 男声"),
    ("minji", "Korean · female", "韩语 · 女声"),
    ("junho", "Korean · male", "韩语 · 男声"),
    ("lena", "German · female", "德语 · 女声"),
    ("jonas", "German · male", "德语 · 男声"),
    ("felix", "German · male", "德语 · 男声"),
    ("lucia", "Spanish · female", "西班牙语 · 女声"),
    ("carmen", "Spanish · female", "西班牙语 · 女声"),
    ("diego", "Spanish · male", "西班牙语 · 男声"),
    ("giulia", "Italian · female", "意大利语 · 女声"),
    ("marco", "Italian · male", "意大利语 · 男声"),
    ("beatriz", "Portuguese · female", "葡萄牙语 · 女声"),
    ("rafael", "Portuguese · male", "葡萄牙语 · 男声"),
    ("camille", "French · female", "法语 · 女声"),
    ("chloe", "French · female", "法语 · 女声"),
    ("louis", "French · male", "法语 · 男声"),
];
const FIELDS: &[&str] = &[
    "voice",
    "default_speech",
    "audio_retention_days",
    "audio_play_limit",
];
static SLOT: Semaphore = Semaphore::const_new(1);

#[derive(Default)]
pub struct NeuTts;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    voice: String,
    #[serde(rename = "default_speech")]
    _default_speech: Option<bool>,
    audio_retention_days: Option<u16>,
    #[serde(rename = "audio_play_limit")]
    _audio_play_limit: Option<u16>,
}

fn settings(value: &Value) -> Result<Settings, SendError> {
    let s: Settings = config(value)?;
    if (!VOICES.iter().any(|(id, _, _)| *id == s.voice) && !voices::is_custom(&s.voice))
        || s.audio_retention_days
            .is_some_and(|d| audio_retention_ms(d).is_none())
    {
        return Err(SendError::new(
            "neutts_config",
            "Invalid voice or audio retention",
            false,
        ));
    }
    Ok(s)
}

impl Plugin for NeuTts {
    fn manifest(&self) -> PluginManifest {
        let voices: Vec<_> = VOICES.iter().map(|(id, _, _)| id).collect();
        let labels: serde_json::Map<_, _> = VOICES
            .iter()
            .map(|(id, en, zh)| {
                (
                    id.to_string(),
                    json!({"en":format!("{en} · {id}"),"zh-CN":format!("{zh} · {id}")}),
                )
            })
            .collect();
        PluginManifest::new("neutts", "NeuTTS Mini 1", env!("CARGO_PKG_VERSION"),
            PluginService::ContentTransform { artifacts: true, options: Default::default() },
            json!({
                "type":"object", "required":["voice"], "additionalProperties":false,
                "x-anser-ui":{"label":{"en":"NeuTTS Mini 1 (local)","zh-CN":"NeuTTS 本地语音"},"form_fields":FIELDS},
                "properties":{
                    "voice":{"type":"string","enum":voices,"default":"mei","x-anser-ui":{"option_labels":labels,"label":{"en":"Voice","zh-CN":"音色"}}},
                    "default_speech":{"type":"boolean","default":false,"x-anser-ui":{"label":{"en":"Use for voice notifications instead of OpenAI TTS","zh-CN":"替代 OpenAI TTS，作为默认语音通知引擎"}}},
                    "audio_play_limit":{"type":"integer","minimum":0,"maximum":65535,"default":0,"x-anser-ui":{"label":{"en":"Delete after plays (0: unlimited)","zh-CN":"播放几次后删除（0 不限）"},"description":{"en":"New recordings only. Completed plays across all recipients share this limit. Expiry still applies.","zh-CN":"仅对新音频生效，所有收件人合计，按客户端上报的播放完成次数计。保留天数仍生效。"}}},
            "audio_retention_days":{"type":"integer","minimum":1,"maximum":MAX_AUDIO_RETENTION_DAYS,"default":DEFAULT_AUDIO_RETENTION_DAYS,"x-anser-ui":{"label":{"en":"Audio retention (days)","zh-CN":"音频保留天数"}}}
                }
            })).with_editor(ConfigEditor::new(FIELDS))
    }
}

// Move the permit into the worker: request cancellation must not allow model replacement
// while native inference is still using the files.
async fn exclusive<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SendError> + Send + 'static,
) -> Result<T, SendError> {
    let permit = SLOT
        .try_acquire()
        .map_err(|_| SendError::new("neutts_busy", "NeuTTS is busy", true))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .map_err(|_| SendError::new("neutts_worker", "NeuTTS worker failed", true))?
}

fn model_files(japanese: bool) -> Downloader {
    let files = Downloader::new(Source::ModelScope);
    if japanese {
        files.with_japanese()
    } else {
        files
    }
}

/// Install or repair the pinned base model, never an executable or a voice.
pub async fn download_model(value: &Value) -> Result<(), SendError> {
    let voice = settings(value)?.voice;
    install(move || Ok(model_files(japanese(&voice)?))).await
}

fn japanese(voice: &str) -> Result<bool, SendError> {
    if voices::is_custom(voice) {
        return Ok(voices::load(voice)?.language == "ja");
    }
    Ok(matches!(voice, "haruka" | "kenji"))
}

async fn install(
    files: impl FnOnce() -> Result<Downloader, SendError> + Send + 'static,
) -> Result<(), SendError> {
    exclusive(move || {
        let downloader = files()?;
        let cache = downloader
            .cache_path()
            .map_err(|_| SendError::new("neutts_cache", "Set NEUTTS_CACHE_DIR", false))?;
        downloader
            .download_with_transport(
                cache,
                |url| {
                    reqwest::blocking::Client::builder()
                        .https_only(true)
                        .user_agent(concat!("Anser-NeuTTS/", env!("CARGO_PKG_VERSION")))
                        .connect_timeout(std::time::Duration::from_secs(20))
                        .timeout(std::time::Duration::from_secs(180))
                        .build()
                        .and_then(|client| client.get(url).send())
                        .and_then(reqwest::blocking::Response::error_for_status)
                        .map_err(std::io::Error::other)
                },
                |_| {},
            )
            .map_err(|_| {
                SendError::new(
                    "neutts_download",
                    "Check ModelScope connectivity, NEUTTS_CACHE_DIR and disk space",
                    true,
                )
            })
    })
    .await
}

impl ContentTransformService for NeuTts {
    fn validate_settings(&self, value: &Value) -> Result<(), SendError> {
        let voice = settings(value)?.voice;
        if voices::is_custom(&voice) {
            voices::load(&voice)?;
        }
        Ok(())
    }

    fn transform<'a>(
        &'a self,
        value: &'a Value,
        message: Message,
    ) -> PluginFuture<'a, TransformOutput> {
        Box::pin(async move {
            let voice = settings(value)?.voice;
            let body = plain_body(&message, message.body.len());
            let text = if body.trim().is_empty() {
                message.title.trim()
            } else {
                body.trim()
            };
            if text.is_empty() || text.chars().count() > 256 || text.contains('\0') {
                return Err(SendError::new(
                    "neutts_input",
                    "Use 1–256 characters for a local speech prompt",
                    false,
                ));
            }
            let text = text.to_owned();
            let bytes = exclusive(move || synthesize(&voice, &text)).await?;
            Ok(TransformOutput {
                message,
                artifacts: vec![TransformArtifact {
                    name: "speech.mp3".into(),
                    content_type: "audio/mpeg".into(),
                    content_base64: STANDARD.encode(bytes),
                }],
            })
        })
    }
}

fn open_model(downloader: Downloader) -> Result<(neutts_mini_1::Model, PathBuf), SendError> {
    let runtime_error = || {
        SendError::new(
            "neutts_runtime",
            "Set ANSER_NEUTTS_RUNTIME to the trusted NeuTTS 2.0.1 directory with stock voices",
            false,
        )
    };
    let model_error = || {
        SendError::new(
            "neutts_model",
            "Download or repair the NeuTTS model in plugin settings",
            false,
        )
    };
    let path = std::env::var_os("ANSER_NEUTTS_RUNTIME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(runtime_error)?;

    let cache = downloader.cache_path().map_err(|_| model_error())?;
    if downloader
        .verify(&cache)
        .map_err(|_| model_error())?
        .iter()
        .any(|file| file.status != FileStatus::Valid)
    {
        return Err(model_error());
    }
    // SAFETY: the operator supplies a trusted, immutable 2.0.1 installation via the
    // server environment only. The SDK verified model hashes under the exclusive permit.
    let runtime = unsafe { Runtime::load(&path) }.map_err(|_| runtime_error())?;
    let model = runtime.open(cache).map_err(|_| model_error())?;
    Ok((model, path))
}

fn synthesize(voice: &str, text: &str) -> Result<Vec<u8>, SendError> {
    let custom = voices::is_custom(voice)
        .then(|| voices::load(voice))
        .transpose()?;
    let needs_ja = custom
        .as_ref()
        .map_or(matches!(voice, "haruka" | "kenji"), |data| {
            data.language == "ja"
        });
    let (mut model, path) = open_model(model_files(needs_ja))?;
    let runtime_error = || SendError::new("neutts_voice", "Cannot open the selected voice", false);
    let (file, data) = if let Some(info) = custom {
        (voices::directory(voice)?.join("voice.mtv"), info)
    } else {
        let stock = path.join("voices");
        let mut catalog: std::collections::HashMap<String, voices::Metadata> =
            std::fs::read(stock.join("voices.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .ok_or_else(runtime_error)?;
        (
            stock.join(format!("{voice}.mtv")),
            catalog.remove(voice).ok_or_else(runtime_error)?,
        )
    };
    let language = data.language.parse().map_err(|_| runtime_error())?;
    let mut speaker = model
        .open_voice(file, &data.transcript, language)
        .map_err(|_| runtime_error())?;
    let audio = speaker
        .synthesize_long(text)
        .map_err(|_| SendError::new("neutts_synthesis", "Speech synthesis failed", false))?;
    if audio.cut_short || audio.samples.is_empty() {
        return Err(SendError::new(
            "neutts_incomplete",
            "Incomplete speech; try a shorter prompt",
            false,
        ));
    }
    encode(&audio.samples)
}

fn encode(samples: &[f32]) -> Result<Vec<u8>, SendError> {
    let error = || SendError::new("neutts_mp3", "Could not encode speech as MP3", false);
    let mut encoder = Encoder::new(chelys_mp3::Config::new(
        SAMPLE_RATE,
        ChannelMode::Mono,
        Rate::Constant { kbps: 64 },
    ))
    .map_err(|_| error())?;
    let mut bytes = Vec::new();
    encoder
        .encode_interleaved(samples, &mut bytes)
        .map_err(|_| error())?;
    encoder.finish(&mut bytes);
    if bytes.is_empty() || bytes.len() > MAX_TRANSFORM_ARTIFACT_BYTES {
        return Err(error());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_path_overrides_and_missing_voices() {
        for bad in [
            json!({"voice":"../mei"}),
            json!({"voice":"mei","runtime":"/tmp"}),
            json!({"voice":"wei","audio_retention_days":0}),
        ] {
            assert!(NeuTts.validate_settings(&bad).is_err());
        }
        NeuTts
            .validate_settings(&json!({"voice":"mei","default_speech":true}))
            .unwrap();
    }

    #[test]
    fn mono_mp3_frame() {
        assert!(encode(&[0.0; 2400]).unwrap().starts_with(&[0xff, 0xf3]));
    }

    #[tokio::test]
    #[ignore = "requires trusted ANSER_NEUTTS_RUNTIME and populated NEUTTS_CACHE_DIR"]
    async fn offline_prompt() {
        let out = NeuTts
            .transform(
                &json!({"voice":"mei"}),
                Message {
                    body: "你好，任务完成。".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(out.artifacts[0].content_type, "audio/mpeg");
        assert!(
            STANDARD
                .decode(&out.artifacts[0].content_base64)
                .unwrap()
                .len()
                > 1024
        );
    }
}
