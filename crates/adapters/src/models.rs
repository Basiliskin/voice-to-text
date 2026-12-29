//! Finds models in the Hugging Face cache. The app itself never uses the network:
//! downloading is a command the user runs.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use voice_to_text_core::ModelFile;

pub fn locate(model: &ModelFile) -> Result<PathBuf> {
    let hub = match std::env::var_os("HF_HOME") {
        Some(home) => PathBuf::from(home),
        None => std::env::home_dir().context("no home folder")?.join(".cache/huggingface"),
    };
    locate_in(&hub.join("hub"), model)
}

fn locate_in(hub: &Path, model: &ModelFile) -> Result<PathBuf> {
    let repo = hub.join(format!("models--{}", model.repo.replace('/', "--")));
    let revision = std::fs::read_to_string(repo.join("refs/main")).unwrap_or_default();
    let file = repo.join("snapshots").join(revision.trim()).join(&model.file);
    if !file.is_file() {
        bail!("a model is missing. Download it with: hf download {} {}", model.repo, model.file);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_current_version_or_says_how_to_get_it() {
        let hub = tempfile::tempdir().unwrap();
        let model = ModelFile { repo: "org/name".into(), file: "model.bin".into() };
        assert!(locate_in(hub.path(), &model).unwrap_err().to_string().ends_with("hf download org/name model.bin"));

        let repo = hub.path().join("models--org--name");
        std::fs::create_dir_all(repo.join("refs")).unwrap();
        std::fs::create_dir_all(repo.join("snapshots/abc")).unwrap();
        std::fs::write(repo.join("refs/main"), "abc").unwrap();
        std::fs::write(repo.join("snapshots/abc/model.bin"), "").unwrap();
        assert_eq!(locate_in(hub.path(), &model).unwrap(), repo.join("snapshots/abc/model.bin"));
    }
}
