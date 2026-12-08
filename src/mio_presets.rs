//! Instance-local `MioTTS` custom speaker preset storage (`<state_dir>/mio-presets/*.safetensors`).
//!
//! Built-in presets stay on the shared `voice-desk-miotts` backend, while custom speaker embeddings
//! live inside each `voice-desk` instance's `--state` directory so separate instances (such as
//! normal and R18 sets) never share custom preset names or speaker embeddings.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

pub const BUILTIN_PRESETS: &[&str] = &["en_female", "en_male", "jp_female", "jp_male"];

#[derive(Debug, PartialEq, Eq)]
pub enum PresetStoreError {
    InvalidId(String),
    BuiltinProtected(String),
    NotFound(String),
    InvalidPayload(String),
    Io(String),
}

pub fn is_builtin(preset_id: &str) -> bool {
    BUILTIN_PRESETS.contains(&preset_id)
}

/// Validates a preset identifier so it cannot escape the presets directory.
pub fn validate_preset_id(raw: &str) -> Result<String, PresetStoreError> {
    let cleaned = raw.trim();
    let bytes = cleaned.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-');
    if !valid {
        return Err(PresetStoreError::InvalidId(
            "プリセットIDは半角英数字で始まり、半角英数字・_・- のみ（最大64文字）で指定してください。"
                .to_owned(),
        ));
    }
    Ok(cleaned.to_owned())
}

/// Lists valid regular `.safetensors` custom preset files in `dir` (excluding symlinks and builtins).
pub fn list_custom_presets(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names = BTreeSet::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        let is_st = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("safetensors"));
        if is_st
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && let Ok(cleaned) = validate_preset_id(stem)
            && !is_builtin(&cleaned)
        {
            names.insert(cleaned);
        }
    }
    names.into_iter().collect()
}

/// Merges upstream built-in presets (ignoring any shared custom presets) with instance-local custom presets.
pub fn merge_preset_listing(upstream_builtin: &[String], custom: Vec<String>) -> Value {
    let builtin_set: BTreeSet<String> = upstream_builtin
        .iter()
        .map(|s| s.trim())
        .filter(|s| is_builtin(s))
        .map(str::to_owned)
        .collect();
    let custom_set: BTreeSet<String> = custom
        .into_iter()
        .filter(|s| !is_builtin(s) && validate_preset_id(s).is_ok())
        .collect();
    let all_set: BTreeSet<String> = builtin_set.union(&custom_set).cloned().collect();

    let builtin: Vec<String> = builtin_set.into_iter().collect();
    let custom_vec: Vec<String> = custom_set.into_iter().collect();
    let presets: Vec<String> = all_set.into_iter().collect();
    json!({
        "presets": presets,
        "builtin": builtin,
        "custom": custom_vec,
    })
}

fn validate_safetensors_payload(bytes: &[u8]) -> Result<(), PresetStoreError> {
    let Some(len_bytes) = bytes.get(..8) else {
        return Err(PresetStoreError::InvalidPayload(
            "話者埋め込みデータが短すぎます。".to_owned(),
        ));
    };
    let header_len = usize::try_from(u64::from_le_bytes(
        len_bytes.try_into().expect("8-byte slice"),
    ))
    .unwrap_or(usize::MAX);
    if header_len == 0 || header_len > 65_536 || bytes.len() <= 8 + header_len {
        return Err(PresetStoreError::InvalidPayload(
            "不正な safetensors ヘッダーです。".to_owned(),
        ));
    }
    let header: Value = serde_json::from_slice(&bytes[8..8 + header_len]).map_err(|e| {
        PresetStoreError::InvalidPayload(format!("不正な safetensors JSON ヘッダーです: {e}"))
    })?;
    if !header.is_object() {
        return Err(PresetStoreError::InvalidPayload(
            "safetensors ヘッダーがオブジェクトではありません。".to_owned(),
        ));
    }
    Ok(())
}

fn resolve_contained_file(dir: &Path, filename: &str) -> Result<Option<PathBuf>, PresetStoreError> {
    if !dir.exists() {
        return Ok(None);
    }
    let root = dir
        .canonicalize()
        .map_err(|e| PresetStoreError::Io(format!("プリセット保存先を確認できません: {e}")))?;
    let candidate = root.join(filename);
    let Ok(meta) = std::fs::symlink_metadata(&candidate) else {
        return Ok(None);
    };
    if meta.file_type().is_symlink() {
        return Err(PresetStoreError::InvalidId(format!(
            "不正なプリセットパスです: {filename}"
        )));
    }
    let resolved = candidate
        .canonicalize()
        .map_err(|e| PresetStoreError::Io(format!("プリセットファイルを確認できません: {e}")))?;
    if resolved.parent() != Some(root.as_path()) || !resolved.is_file() {
        return Err(PresetStoreError::InvalidId(format!(
            "不正なプリセットパスです: {filename}"
        )));
    }
    Ok(Some(resolved))
}

/// Atomically stores `.safetensors` speaker embedding bytes in `dir`.
pub fn save_custom_preset_bytes(
    dir: &Path,
    preset_id: &str,
    safetensors_bytes: &[u8],
) -> Result<String, PresetStoreError> {
    let cleaned = validate_preset_id(preset_id)?;
    if is_builtin(&cleaned) {
        return Err(PresetStoreError::BuiltinProtected(format!(
            "既定プリセット {cleaned} は上書きできません。"
        )));
    }
    validate_safetensors_payload(safetensors_bytes)?;
    std::fs::create_dir_all(dir)
        .map_err(|e| PresetStoreError::Io(format!("プリセット保存先を作成できません: {e}")))?;
    let filename = format!("{cleaned}.safetensors");
    if let Ok(meta) = std::fs::symlink_metadata(dir.join(&filename))
        && meta.file_type().is_symlink()
    {
        return Err(PresetStoreError::InvalidId(format!(
            "不正なプリセットパスです: {filename}"
        )));
    }
    let dest = dir.join(&filename);
    let tmp = dir.join(format!(".{cleaned}.{}.tmp", uuid::Uuid::new_v4().simple()));
    if let Err(err) = std::fs::write(&tmp, safetensors_bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(PresetStoreError::Io(format!(
            "プリセットの一時保存に失敗しました: {err}"
        )));
    }
    if let Err(err) = std::fs::rename(&tmp, &dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(PresetStoreError::Io(format!(
            "プリセットの保存に失敗しました: {err}"
        )));
    }
    Ok(cleaned)
}

/// Reads an instance-local custom preset `.safetensors` file if present.
pub fn load_custom_preset_bytes(
    dir: &Path,
    preset_id: &str,
) -> Result<Option<Vec<u8>>, PresetStoreError> {
    let cleaned = validate_preset_id(preset_id)?;
    if is_builtin(&cleaned) {
        return Ok(None);
    }
    let Some(path) = resolve_contained_file(dir, &format!("{cleaned}.safetensors"))? else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path)
        .map_err(|e| PresetStoreError::Io(format!("プリセットを読めません: {e}")))?;
    validate_safetensors_payload(&bytes)?;
    Ok(Some(bytes))
}

/// Deletes an instance-local custom preset `.safetensors` file.
pub fn delete_custom_preset_file(dir: &Path, preset_id: &str) -> Result<String, PresetStoreError> {
    let cleaned = validate_preset_id(preset_id)?;
    if is_builtin(&cleaned) {
        return Err(PresetStoreError::BuiltinProtected(format!(
            "既定プリセット {cleaned} は削除できません。"
        )));
    }
    let Some(path) = resolve_contained_file(dir, &format!("{cleaned}.safetensors"))? else {
        return Err(PresetStoreError::NotFound(format!(
            "プリセットが見つかりません: {cleaned}"
        )));
    };
    std::fs::remove_file(&path)
        .map_err(|e| PresetStoreError::Io(format!("プリセットの削除に失敗しました: {e}")))?;
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_safetensors() -> Vec<u8> {
        let header =
            br#"{"global_embedding":{"dtype":"F32","shape":[128],"data_offsets":[0,512]}}"#;
        let mut out = Vec::with_capacity(8 + header.len() + 512);
        out.extend_from_slice(&(header.len() as u64).to_le_bytes());
        out.extend_from_slice(header);
        out.resize(out.len() + 512, 0);
        out
    }

    #[test]
    fn validates_ids_protects_builtins_and_merges_only_upstream_builtins() {
        assert_eq!(
            validate_preset_id("  voice_01-a "),
            Ok("voice_01-a".to_owned()),
            "trims and accepts valid id"
        );
        for bad in [
            "",
            "  ",
            ".",
            "..",
            "../x",
            "a/b",
            "-bad",
            "_bad",
            "日本語",
            &"a".repeat(65),
        ] {
            assert!(
                matches!(validate_preset_id(bad), Err(PresetStoreError::InvalidId(_))),
                "rejects {bad:?}"
            );
        }

        let merged = merge_preset_listing(
            &[
                "jp_male".to_owned(),
                "jp_female".to_owned(),
                "leaked_shared_custom".to_owned(),
            ],
            vec!["my_voice".to_owned(), "jp_female".to_owned()],
        );
        assert_eq!(
            merged["builtin"],
            json!(["jp_female", "jp_male"]),
            "only true builtins kept from upstream"
        );
        assert_eq!(
            merged["custom"],
            json!(["my_voice"]),
            "local custom excludes builtins"
        );
        assert_eq!(
            merged["presets"],
            json!(["jp_female", "jp_male", "my_voice"]),
            "combined sorted presets"
        );
    }

    #[test]
    fn saves_loads_deletes_and_blocks_symlinks_and_malformed_safetensors() {
        let dir = tempfile::tempdir().unwrap();
        let payload = sample_safetensors();

        assert!(
            matches!(
                save_custom_preset_bytes(dir.path(), "jp_female", &payload),
                Err(PresetStoreError::BuiltinProtected(_))
            ),
            "cannot overwrite builtin"
        );
        assert!(
            matches!(
                save_custom_preset_bytes(dir.path(), "bad_bytes", b"short"),
                Err(PresetStoreError::InvalidPayload(_))
            ),
            "rejects invalid safetensors payload"
        );

        let saved_id = save_custom_preset_bytes(dir.path(), "hero_1", &payload).unwrap();
        assert_eq!(saved_id, "hero_1", "returns cleaned preset id");
        assert_eq!(
            list_custom_presets(dir.path()),
            vec!["hero_1"],
            "lists saved preset"
        );
        assert_eq!(
            load_custom_preset_bytes(dir.path(), "hero_1").unwrap(),
            Some(payload.clone()),
            "loads exact bytes"
        );
        assert_eq!(
            load_custom_preset_bytes(dir.path(), "missing_one").unwrap(),
            None,
            "missing preset returns None"
        );

        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            let secret = outside.path().join("secret.safetensors");
            std::fs::write(&secret, &payload).unwrap();
            std::os::unix::fs::symlink(&secret, dir.path().join("escape.safetensors")).unwrap();
            assert!(
                !list_custom_presets(dir.path()).contains(&"escape".to_owned()),
                "symlinks excluded from listing"
            );
            assert!(
                matches!(
                    load_custom_preset_bytes(dir.path(), "escape"),
                    Err(PresetStoreError::InvalidId(_))
                ),
                "symlink rejected on load"
            );
            assert!(
                matches!(
                    delete_custom_preset_file(dir.path(), "escape"),
                    Err(PresetStoreError::InvalidId(_))
                ),
                "symlink rejected on delete"
            );
            assert!(secret.exists(), "outside target untouched");
        }

        assert!(
            matches!(
                delete_custom_preset_file(dir.path(), "jp_male"),
                Err(PresetStoreError::BuiltinProtected(_))
            ),
            "cannot delete builtin"
        );
        assert_eq!(
            delete_custom_preset_file(dir.path(), "hero_1").unwrap(),
            "hero_1",
            "deletes custom preset"
        );
        assert!(
            matches!(
                delete_custom_preset_file(dir.path(), "hero_1"),
                Err(PresetStoreError::NotFound(_))
            ),
            "second delete returns NotFound"
        );
    }
}
