//! What the app has downloaded, and deleting it again to free disk space.
//!
//! Only BUA Dive's own folders are touched: a copy in the shared Hugging Face cache belongs to other
//! tools as well.

use anyhow::{Context, Result};
use buadive_core::SpeechModel;
use std::path::{Path, PathBuf};

/// Something the app downloads that the user can delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Downloaded {
    Speech(SpeechModel),
    /// The Piper voice that reads replies aloud (Windows).
    ReplyVoice,
    DiveVision,
    OneJev,
    Reflex,
}

/// Where each kind of download lives.
struct Folders {
    /// `BUADive-Computer`, which holds `models` and `voice-0.6`.
    base: PathBuf,
}

impl Folders {
    fn current() -> Option<Self> {
        Some(Self { base: buadive_core::paths::local_data_root()?.join("BUADive-Computer") })
    }

    fn files(&self, item: Downloaded) -> Vec<PathBuf> {
        match item {
            Downloaded::Speech(model) => self.speech_files(model),
            Downloaded::ReplyVoice => files_under(&self.base.join("models").join("piper-lessac-2023.11.14-2")),
            Downloaded::DiveVision => pack_files(&self.base.join("vision-pack")),
            Downloaded::OneJev => pack_files(&self.base.join("onejev-pack")),
            Downloaded::Reflex => pack_files(&self.base.join("reflex-pack")),
        }
    }

    fn speech_files(&self, model: SpeechModel) -> Vec<PathBuf> {
        // Other quantizations of the same model that the app also accepts.
        let others: &[&str] = match model {
            SpeechModel::Cohere2Nano => &[
                "cohere-transcribe-2.0-nano-Q8_0.gguf",
                "cohere-transcribe-2.0-nano-Q5_K_M.gguf",
                "cohere-transcribe-2.0-nano-Q6_K.gguf",
            ],
            SpeechModel::Moonshine => &["moonshine-streaming-medium-F16.gguf"],
            _ => &[],
        };
        ["models", "voice-0.6"]
            .iter()
            .flat_map(|dir| {
                let dir = self.base.join(dir);
                std::iter::once(model.file_name())
                    .chain(others.iter().copied())
                    .flat_map(move |name| [dir.join(name), dir.join(format!("{name}.gz.part"))])
            })
            .filter(|path| path.is_file())
            .collect()
    }

    fn bytes(&self, item: Downloaded) -> u64 {
        self.files(item).iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum()
    }

    fn delete(&self, item: Downloaded) -> Result<()> {
        let files = self.files(item);
        for file in &files {
            std::fs::remove_file(file).with_context(|| format!("delete {}", file.display()))?;
        }
        // The folders that existed only for this download go too, once empty.
        let shared = [self.base.clone(), self.base.join("models"), self.base.join("voice-0.6")];
        let mut folders: Vec<&Path> = files.iter().filter_map(|f| f.parent()).collect();
        folders.sort_by_key(|f| std::cmp::Reverse(f.as_os_str().len()));
        folders.dedup();
        for folder in folders {
            remove_empty(folder, &shared);
        }
        Ok(())
    }
}

/// The weights, grammars and unfinished downloads of a local AI pack. Anything else the user put
/// there stays.
fn pack_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    ["gguf", "gbnf", "part"].iter().any(|known| e.eq_ignore_ascii_case(known))
                })
        })
        .collect()
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .flat_map(|entry| {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => files_under(&path),
                _ => vec![path],
            }
        })
        .collect()
}

/// Removes `folder` and its parents while they are empty, stopping at the ones in `keep`.
fn remove_empty(folder: &Path, keep: &[PathBuf]) {
    let mut folder = folder;
    while !keep.iter().any(|kept| kept == folder) && std::fs::remove_dir(folder).is_ok() {
        let Some(parent) = folder.parent() else { break };
        folder = parent;
    }
}

const ALL_EXTRAS: [Downloaded; 4] =
    [Downloaded::ReplyVoice, Downloaded::DiveVision, Downloaded::OneJev, Downloaded::Reflex];

/// Everything downloaded right now, with its size on disk.
pub fn downloaded() -> Vec<(Downloaded, u64)> {
    let Some(folders) = Folders::current() else { return Vec::new() };
    SpeechModel::ALL
        .into_iter()
        .map(Downloaded::Speech)
        .chain(ALL_EXTRAS)
        .map(|item| (item, folders.bytes(item)))
        .filter(|(_, bytes)| *bytes > 0)
        .collect()
}

/// Deletes a download's files. Fails while something still has one open.
pub fn delete(item: Downloaded) -> Result<()> {
    Folders::current().context("Missing local application folder")?.delete(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> Folders {
        let base = std::env::temp_dir().join(format!("buadive-storage-{}", buadive_core::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        Folders { base }
    }

    fn put(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0; bytes]).unwrap();
    }

    #[test]
    fn deleting_a_speech_model_removes_its_copies_and_leaves_the_rest() {
        let folders = scratch();
        let nano = SpeechModel::Cohere2Nano.file_name();
        let other = SpeechModel::TinyAsrBengali.file_name();
        put(&folders.base.join("models").join(nano), 3);
        put(&folders.base.join("voice-0.6").join("cohere-transcribe-2.0-nano-Q8_0.gguf"), 4);
        put(&folders.base.join("voice-0.6").join("silero_vad.onnx"), 1);
        put(&folders.base.join("models").join(other), 5);

        let item = Downloaded::Speech(SpeechModel::Cohere2Nano);
        assert_eq!(folders.bytes(item), 7);
        folders.delete(item).unwrap();
        assert_eq!(folders.bytes(item), 0);
        assert!(folders.base.join("models").join(other).is_file());
        assert!(folders.base.join("voice-0.6").join("silero_vad.onnx").is_file());
        assert!(folders.base.join("models").is_dir());
        std::fs::remove_dir_all(&folders.base).unwrap();
    }

    #[test]
    fn deleting_a_pack_keeps_files_it_does_not_know() {
        let folders = scratch();
        let pack = folders.base.join("onejev-pack");
        put(&pack.join("OneJev-0.8B.Q4_K_M.gguf"), 10);
        put(&pack.join("OneJev-0.8B.mmproj-Q8_0.gguf.part"), 2);
        put(&pack.join("notes.txt"), 1);
        assert_eq!(folders.bytes(Downloaded::OneJev), 12);
        folders.delete(Downloaded::OneJev).unwrap();
        assert!(pack.join("notes.txt").is_file());

        let voice = folders.base.join("models").join("piper-lessac-2023.11.14-2");
        put(&voice.join("piper").join("piper.exe"), 6);
        put(&voice.join("installed"), 1);
        folders.delete(Downloaded::ReplyVoice).unwrap();
        assert!(!voice.exists());
        assert!(folders.base.join("models").is_dir());
        std::fs::remove_dir_all(&folders.base).unwrap();
    }
}
