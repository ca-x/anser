//! Private per-instance voice library. Only opaque generated IDs reach the filesystem.
use super::{exclusive, install, model_files, open_model};
use anser_plugin_api::SendError;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use neutts_mini_1::Language;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub(super) struct Metadata {
    #[serde(default)]
    name: String,
    pub(super) language: String,
    pub(super) transcript: String,
}

#[derive(Serialize)]
pub struct Voice {
    pub id: String,
    pub name: String,
    pub language: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    name: String,
    language: String,
    transcript: String,
    pcm_base64: String,
    consent: bool,
}

fn invalid() -> SendError {
    SendError::new(
        "neutts_recording",
        "Check consent, name, language, transcript and 3–20 seconds of audible 24 kHz mono PCM16",
        false,
    )
}

fn storage() -> SendError {
    SendError::new(
        "neutts_library",
        "Cannot access the custom voice in NEUTTS_CACHE_DIR",
        false,
    )
}

fn language(tag: &str) -> Result<Language, SendError> {
    tag.parse::<Language>()
        .ok()
        .filter(|l| l.as_str() == tag)
        .ok_or_else(invalid)
}

fn root() -> Result<PathBuf, SendError> {
    Ok(model_files(false)
        .cache_path()
        .map_err(|_| storage())?
        .join("anser-voices"))
}

pub(super) fn is_custom(id: &str) -> bool {
    id.strip_prefix("clone-").is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

pub(super) fn directory(id: &str) -> Result<PathBuf, SendError> {
    if !is_custom(id) {
        return Err(storage());
    }
    Ok(root()?.join(id))
}

fn read(dir: &Path) -> Result<Metadata, SendError> {
    let bytes = fs::read(dir.join("voice.json")).map_err(|_| storage())?;
    serde_json::from_slice(&bytes).map_err(|_| storage())
}

fn write(dir: &Path, data: &Metadata) -> Result<(), SendError> {
    let file = tempfile::NamedTempFile::new_in(dir).map_err(|_| storage())?;
    serde_json::to_writer(file.as_file(), data).map_err(|_| storage())?;
    file.as_file().sync_all().map_err(|_| storage())?;
    file.persist(dir.join("voice.json"))
        .map_err(|_| storage())?;
    Ok(())
}

fn inventory() -> Result<Vec<Voice>, SendError> {
    let mut items = vec![];
    let dir = root()?;
    if !dir.try_exists().map_err(|_| storage())? {
        return Ok(items);
    }
    for entry in fs::read_dir(dir).map_err(|_| storage())? {
        let entry = entry.map_err(|_| storage())?;
        let id = entry.file_name().to_string_lossy().into_owned();
        if !is_custom(&id) || !entry.file_type().map_err(|_| storage())?.is_dir() {
            continue;
        }
        let data = read(&entry.path())?;
        items.push(Voice {
            id,
            name: data.name,
            language: data.language,
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

fn check_name(name: &str, except: &str) -> Result<(), SendError> {
    if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err(invalid());
    }
    let voices = inventory()?;
    if except.is_empty() && voices.len() >= 128 {
        return Err(SendError::new(
            "neutts_limit",
            "Delete a voice before adding more (128 maximum)",
            false,
        ));
    }
    if voices.iter().any(|v| v.name == name && v.id != except) {
        return Err(SendError::new(
            "neutts_duplicate",
            "Voice name already exists",
            false,
        ));
    }
    Ok(())
}

pub async fn list() -> Result<Vec<Voice>, SendError> {
    // Directory publication and metadata replacement are atomic. A long model
    // download or synthesis must not hide voice options from the editor.
    tokio::task::spawn_blocking(inventory)
        .await
        .map_err(|_| storage())?
}

pub async fn download_encoder(tag: String) -> Result<(), SendError> {
    language(&tag)?;
    install(move || Ok(model_files(tag == "ja").with_voice_encoder())).await
}

fn samples(encoded: &str) -> Result<Vec<f32>, SendError> {
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid())?;
    if !(144_000..=960_000).contains(&bytes.len()) || !bytes.len().is_multiple_of(2) {
        return Err(invalid());
    }
    let pcm: Vec<_> = bytes
        .chunks_exact(2)
        .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0)
        .collect();
    if !pcm.iter().any(|s| s.abs() > 0.002) {
        return Err(invalid());
    }
    Ok(pcm)
}

pub async fn create(input: Recording) -> Result<Voice, SendError> {
    exclusive(move || {
        let name = input.name.trim().to_owned();
        let text = input.transcript.trim();
        if !input.consent || text.is_empty() || text.len() > 4096 || text.contains('\0') {
            return Err(invalid());
        }
        check_name(&name, "")?;
        let lang = language(&input.language)?;
        let pcm = samples(&input.pcm_base64)?;
        let (mut model, _) = open_model(model_files(input.language == "ja").with_voice_encoder())?;
        let dir = root()?;
        fs::create_dir_all(&dir).map_err(|_| storage())?;
        let mut builder = tempfile::Builder::new();
        builder.prefix(".recording-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let stage = builder.tempdir_in(dir).map_err(|_| storage())?;
        let file = stage.path().join("voice.mtv");
        model
            .create_voice(&pcm, 24000, text, lang, &file)
            .map_err(|_| {
                SendError::new(
                    "neutts_clone",
                    "Voice encoding failed. Check the encoder, recording and transcript.",
                    false,
                )
            })?;
        fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|f| f.sync_all())
            .map_err(|_| storage())?;
        let data = Metadata {
            name,
            language: input.language,
            transcript: text.to_owned(),
        };
        write(stage.path(), &data)?;
        let id = format!("clone-{}", Uuid::new_v4().simple());
        fs::rename(stage.path(), directory(&id)?).map_err(|_| storage())?;
        Ok(Voice {
            id,
            name: data.name,
            language: data.language,
        })
    })
    .await
}

pub async fn rename(id: String, name: String) -> Result<(), SendError> {
    exclusive(move || {
        let dir = directory(&id)?;
        let mut data = read(&dir)?;
        check_name(name.trim(), &id)?;
        data.name = name.trim().to_owned();
        write(&dir, &data)
    })
    .await
}

pub async fn delete(id: String) -> Result<(), SendError> {
    exclusive(move || fs::remove_dir_all(directory(&id)?).map_err(|_| storage())).await
}

pub(super) fn load(id: &str) -> Result<Metadata, SendError> {
    let dir = directory(id)?;
    if !dir.join("voice.mtv").is_file() {
        return Err(storage());
    }
    read(&dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_ids_and_silent_or_malformed_pcm() {
        for id in [
            "mei",
            "../mei",
            "clone-../anything",
            "clone-0000000000000000000000000000000/",
        ] {
            assert!(directory(id).is_err());
        }
        for size in [143_998, 144_000, 144_001, 960_002] {
            assert!(samples(&STANDARD.encode(vec![0; size])).is_err());
        }
        assert!(samples(&STANDARD.encode(vec![1; 144_000])).is_ok());
    }
    #[tokio::test]
    #[ignore = "requires official runtime and isolated model cache with encoder"]
    async fn local_clone_lifecycle() {
        let text = "今天阳光明媚，适合出门散步。请记得带上水杯和钥匙，祝你度过愉快的一天。";
        let (mut model, path) = open_model(model_files(false)).unwrap();
        let stock = path.join("voices");
        let catalog: serde_json::Value =
            serde_json::from_slice(&fs::read(stock.join("voices.json")).unwrap()).unwrap();
        let mut mei = model
            .open_voice(
                stock.join("mei.mtv"),
                catalog["mei"]["transcript"].as_str().unwrap(),
                Language::Chinese,
            )
            .unwrap();
        let audio = mei.synthesize_long(text).unwrap();
        let pcm: Vec<_> = audio
            .samples
            .iter()
            .flat_map(|s| ((s * 32767.) as i16).to_le_bytes())
            .collect();
        let created = create(Recording {
            name: "测试音色".into(),
            language: "zh".into(),
            transcript: text.into(),
            pcm_base64: STANDARD.encode(pcm),
            consent: true,
        })
        .await
        .unwrap();
        let id = created.id;
        assert!(
            super::super::synthesize(&id, "你好，测试成功。")
                .unwrap()
                .len()
                > 256
        );
        rename(id.clone(), "新名称".into()).await.unwrap();
        assert!(
            list()
                .await
                .unwrap()
                .iter()
                .any(|v| v.id == id && v.name == "新名称")
        );
        delete(id.clone()).await.unwrap();
        assert!(!directory(&id).unwrap().exists());
    }
}
