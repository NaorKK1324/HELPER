//! Telegram's TinyASR (<https://github.com/dkaraush/tinyasr>): one small int4 model per language,
//! decoded in pure Rust on the CPU. It needs no speech library, only its model file and the Silero
//! VAD the app already has.

use anyhow::{anyhow, Context, Result};
use std::path::Path;

/// The language of a TinyASR model file, which is named `tinyasr-<language>.tzf`.
pub(crate) fn language_of(model: &Path) -> Option<&str> {
    model.file_name()?.to_str()?.strip_prefix("tinyasr-")?.strip_suffix(".tzf")
}

pub(crate) struct TinyAsr {
    models: tinyasr::Models,
    language: String,
}

impl TinyAsr {
    pub fn load(model: &Path, vad: &Path, n_threads: i32) -> Result<Self> {
        let language = language_of(model)
            .with_context(|| format!("{} is not a TinyASR model", model.display()))?
            .to_string();
        let asr = std::fs::read(model)
            .with_context(|| format!("STT model not found at {}", model.display()))?;
        let vad = std::fs::read(vad)
            .with_context(|| format!("Silero VAD not found at {}", vad.display()))?;
        let mut models = tinyasr::Models::load(tinyasr::Files { asr: &asr, vad: &vad })
            .map_err(|e| anyhow!("TinyASR could not load {}: {e}", model.display()))?;
        // Asked for a language the model lacks, the library quietly picks among its own instead.
        if !models.langs().iter().any(|l| l.eq_ignore_ascii_case(&language)) {
            return Err(anyhow!("{} has no {language} speech", model.display()));
        }
        models.set_threads(n_threads.clamp(1, 16) as usize);
        Ok(Self { models, language })
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn transcribe(&self, samples_16k: &[f32]) -> String {
        let mut text = String::new();
        let pieces = tinyasr::Transcription::new(
            &self.models,
            samples_16k,
            &[self.language.as_str()],
            tinyasr::DEFAULT_BEAM,
        );
        for word in pieces.flatten() {
            if !word.join && !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_comes_from_the_file_name() {
        assert_eq!(language_of(Path::new("models/tinyasr-bn.tzf")), Some("bn"));
        assert_eq!(language_of(Path::new("tinyasr-tr.tzf")), Some("tr"));
        assert_eq!(language_of(Path::new("tinyasr-tr.tzf.gz")), None);
        assert_eq!(language_of(Path::new("cohere-transcribe-2.0-nano-Q4_K_M.gguf")), None);
    }

    #[test]
    #[ignore = "set BUADIVE_TINYASR_MODEL and BUADIVE_TINYASR_VAD to downloaded files"]
    fn a_downloaded_model_loads_and_hears_silence_as_nothing() {
        let model = std::env::var("BUADIVE_TINYASR_MODEL").unwrap();
        let vad = std::env::var("BUADIVE_TINYASR_VAD").unwrap();
        let engine = TinyAsr::load(Path::new(&model), Path::new(&vad), 2).unwrap();
        assert_eq!(engine.transcribe(&[0.0; 16_000]), "");
    }
}
