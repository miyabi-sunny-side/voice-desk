//! Integration tests for multi-backend TTS (`irodori` + `mio-tts`) using pure Rust mock servers.
#![allow(clippy::unwrap_used)]

#[path = "support/mock_comfyui.rs"]
mod mock_comfyui;
#[path = "support/mock_miotts.rs"]
mod mock_miotts;

use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use mock_comfyui::MockComfyUi;
use mock_miotts::MockMioTts;
use serde_json::{Value, json};

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn start_desk_with_env(
    cfg: &std::path::Path,
    state: &std::path::Path,
    port: u16,
    extra_env: &[(&str, &str)],
) -> (ChildGuard, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_voice-desk"));
    cmd.args([
        "--config",
        cfg.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ])
    .env("PORT", port.to_string())
    .env("LOG_LEVEL", "off")
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let child = cmd.spawn().unwrap();
    let guard = ChildGuard(child);
    let base = format!("http://127.0.0.1:{port}");
    let http = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(r) = http.get(format!("{base}/healthz")).send().await
            && r.status().is_success()
        {
            break;
        }
        assert!(Instant::now() < deadline, "voice-desk did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    (guard, base)
}

async fn start_desk(irodori_url: &str, mio_url: &str) -> (ChildGuard, tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let cfg = dir.path().join("config.yaml");
    let state = dir.path().join("state");
    std::fs::write(
        &cfg,
        format!(
            "port: {port}\nengines:\n  irodori:\n    url: {irodori_url}\n  mio-tts:\n    url: {mio_url}\n"
        ),
    )
    .unwrap();
    let (guard, base) = start_desk_with_env(&cfg, &state, port, &[]).await;
    (guard, dir, base)
}

async fn assert_info_reports_both_engines(http: &reqwest::Client, base: &str) {
    let info: Value = http
        .get(format!("{base}/api/info"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let engines = info["engines"].as_array().unwrap();
    assert_eq!(engines.len(), 2, "two engines registered");
    assert_eq!(engines[0]["id"], "irodori", "first engine is irodori");
    assert_eq!(engines[0]["available"], true, "irodori available");
    assert_eq!(engines[1]["id"], "mio-tts", "second engine is mio-tts");
    assert_eq!(engines[1]["available"], true, "mio-tts available");
    assert_eq!(
        engines[1]["models"].as_array().unwrap().len(),
        3,
        "mio-tts models fetched"
    );
    assert_eq!(
        engines[1]["presets"][0], "jp_female",
        "mio-tts presets fetched"
    );
}

#[tokio::test]
async fn multi_backend_irodori_and_miotts_end_to_end() {
    let irodori = MockComfyUi::start().await;
    let mio = MockMioTts::start().await;
    let (_server, _dir, base) = start_desk(irodori.url(), mio.url()).await;
    let http = reqwest::Client::new();

    // 1. /api/info returns both engines, models, capabilities, and MioTTS presets.
    assert_info_reports_both_engines(&http, &base).await;

    // 2. Generate with Irodori voice design, then reuse that WAV as MioTTS zero-shot reference & voice.
    let irodori_gen: Value = http
        .post(format!("{base}/api/generate"))
        .json(&json!({
            "engine": "irodori",
            "mode": "design",
            "caption": "落ち着いた女性",
            "text": "こんにちは"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let irodori_gen_id = irodori_gen["generations"][0]["id"].as_i64().unwrap();
    assert_eq!(
        irodori_gen["generations"][0]["engine"], "irodori",
        "irodori generation records engine"
    );

    // Direct MioTTS zero-shot generation reusing Irodori generation WAV.
    let mio_gen: Value = http
        .post(format!("{base}/api/generate"))
        .json(&json!({
            "engine": "mio-tts",
            "model": "MioTTS-2.6B-Q8_0.gguf",
            "source_generation_id": irodori_gen_id,
            "text": "ミオで読み上げます",
            "llm": { "temperature": 0.7, "top_p": 0.9 }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        mio_gen["generations"][0]["engine"], "mio-tts",
        "mio-tts generation records engine"
    );
    assert_eq!(
        mio_gen["generations"][0]["model"], "MioTTS-2.6B-Q8_0.gguf",
        "mio-tts generation records resolved model"
    );

    // Register a MioTTS zero-shot voice from Irodori generation + a MioTTS preset voice.
    let mio_ref_voice: Value = http
        .post(format!("{base}/api/voices"))
        .json(&json!({
            "name": "ミオ複製話者",
            "engine": "mio-tts",
            "model": "MioTTS-1.2B-Q8_0.gguf",
            "generation_id": irodori_gen_id
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mio_ref_voice_id = mio_ref_voice["id"].as_i64().unwrap();
    assert_eq!(
        mio_ref_voice["engine"], "mio-tts",
        "voice engine is mio-tts"
    );

    let mio_preset_voice: Value = http
        .post(format!("{base}/api/voices"))
        .json(&json!({
            "name": "ミオ既定話者",
            "engine": "mio-tts",
            "model": "MioTTS-0.4B-Q8_0.gguf",
            "preset_id": "jp_female"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mio_preset_voice_id = mio_preset_voice["id"].as_i64().unwrap();
    assert_speech_presets_and_unload(
        &http,
        &base,
        irodori_gen_id,
        mio_ref_voice_id,
        mio_preset_voice_id,
    )
    .await;
}

async fn assert_speech_presets_and_unload(
    http: &reqwest::Client,
    base: &str,
    irodori_gen_id: i64,
    mio_ref_voice_id: i64,
    mio_preset_voice_id: i64,
) {
    // 3. POST /api/speech works for MioTTS voices (video-desk contract).
    for vid in [mio_ref_voice_id, mio_preset_voice_id] {
        let speech = http
            .post(format!("{base}/api/speech"))
            .json(&json!({ "text": "リップシンクテスト", "voice_id": vid }))
            .send()
            .await
            .unwrap();
        assert_eq!(speech.status(), 200, "speech succeeds for voice {vid}");
        assert!(
            speech.headers().contains_key("x-generation-id"),
            "speech returns x-generation-id"
        );
        assert!(
            speech.bytes().await.unwrap().starts_with(b"RIFF"),
            "speech returns WAV bytes"
        );
    }

    // 4. MioTTS preset management from generated audio + delete.
    let saved_preset: Value = http
        .post(format!("{base}/api/engines/mio-tts/presets/from-audio"))
        .json(&json!({ "preset_id": "from_irodori", "generation_id": irodori_gen_id }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved_preset["preset_id"], "from_irodori", "preset created");

    let deleted_preset: Value = http
        .delete(format!("{base}/api/engines/mio-tts/presets/from_irodori"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(deleted_preset["deleted"], "from_irodori", "preset deleted");

    // 5. POST /api/unload supports specific engine and all engines.
    let unload_mio: Value = http
        .post(format!("{base}/api/unload"))
        .json(&json!({ "engine": "mio-tts" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        unload_mio["unloaded"],
        json!(["mio-tts"]),
        "targeted unload"
    );

    let unload_all: Value = http
        .post(format!("{base}/api/unload"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        unload_all["unloaded"],
        json!(["irodori", "mio-tts"]),
        "all engines unloaded"
    );
}

#[tokio::test]
async fn two_instances_sharing_backends_isolate_miotts_presets_and_comfyui_traces() {
    let irodori = MockComfyUi::start().await;
    let mio = MockMioTts::start().await;
    let dir = tempfile::tempdir().unwrap();
    let port_1 = free_port();
    let port_2 = free_port();
    let shared_cfg = dir.path().join("config.yaml");
    std::fs::write(
        &shared_cfg,
        format!(
            "port: {port_1}\nengines:\n  irodori:\n    url: {}\n  mio-tts:\n    url: {}\n",
            irodori.url(),
            mio.url()
        ),
    )
    .unwrap();

    let (_desk_1, base_1) =
        start_desk_with_env(&shared_cfg, &dir.path().join("state-1"), port_1, &[]).await;
    let (_desk_2, base_2) = start_desk_with_env(
        &shared_cfg,
        &dir.path().join("state-2"),
        port_2,
        &[("VOICE_DESK_CLEAN_COMFYUI", "true")],
    )
    .await;
    let http = reqwest::Client::new();

    assert_miotts_preset_isolation(&http, &mio, &base_1, &base_2).await;
    assert_comfyui_trace_isolation(&http, &irodori, &base_2).await;
}

async fn get_json(http: &reqwest::Client, url: String) -> Value {
    http.get(url).send().await.unwrap().json().await.unwrap()
}

async fn assert_miotts_preset_isolation(
    http: &reqwest::Client,
    mio: &MockMioTts,
    base_1: &str,
    base_2: &str,
) {
    let wav_bytes = mock_comfyui::silent_wav_bytes();
    let preset_form = reqwest::multipart::Form::new()
        .text("preset_id", "alt_only_voice")
        .part(
            "file",
            reqwest::multipart::Part::bytes(wav_bytes).file_name("alt.wav"),
        );
    let created: Value = http
        .post(format!("{base_2}/api/engines/mio-tts/presets"))
        .multipart(preset_form)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        created["custom"],
        json!(["alt_only_voice"]),
        "instance 2 lists its custom preset"
    );
    assert!(
        mio.shared_custom_presets().is_empty(),
        "shared voice-desk-miotts presets directory stays clean"
    );

    let list_1 = get_json(http, format!("{base_1}/api/engines/mio-tts/presets")).await;
    assert_eq!(
        list_1["custom"],
        json!([]),
        "instance 1 sees zero custom presets from instance 2"
    );
    let info_1 = get_json(http, format!("{base_1}/api/info")).await;
    assert_eq!(
        info_1["engines"][1]["custom_presets"],
        json!([]),
        "instance 1 /api/info hides instance 2 custom presets"
    );

    let synth_leak = http
        .post(format!("{base_1}/api/generate"))
        .json(&json!({
            "engine": "mio-tts",
            "preset_id": "alt_only_voice",
            "text": "漏洩確認"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        synth_leak.status(),
        404,
        "instance 1 cannot synthesize with instance 2's custom preset"
    );

    let del_leak = http
        .delete(format!(
            "{base_1}/api/engines/mio-tts/presets/alt_only_voice"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(
        del_leak.status(),
        404,
        "instance 1 cannot delete instance 2's custom preset"
    );

    let synth_2 = http
        .post(format!("{base_2}/api/generate"))
        .json(&json!({
            "engine": "mio-tts",
            "preset_id": "alt_only_voice",
            "text": "分離プリセットで合成"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        synth_2.status(),
        200,
        "instance 2 synthesizes with its local custom preset"
    );
    let mio_reqs = mio.tts_requests();
    assert_eq!(
        mio_reqs.last().unwrap()["reference"]["type"],
        "embedding",
        "custom preset synthesis sends inline embedding rather than shared preset_id"
    );
}

async fn assert_comfyui_trace_isolation(
    http: &reqwest::Client,
    irodori: &MockComfyUi,
    base_2: &str,
) {
    let ref_form = reqwest::multipart::Form::new().part(
        "file",
        reqwest::multipart::Part::bytes(b"INSTANCE-2-PRIVATE-REF".to_vec()).file_name("ref.wav"),
    );
    let uploaded_ref: Value = http
        .post(format!("{base_2}/api/references"))
        .multipart(ref_form)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ref_id = uploaded_ref["id"].as_i64().unwrap();

    let irodori_2 = http
        .post(format!("{base_2}/api/generate"))
        .json(&json!({
            "engine": "irodori",
            "mode": "clone",
            "reference_ids": [ref_id],
            "text": "第2インスタンス生成"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(irodori_2.status(), 200, "instance 2 irodori clone succeeds");

    let prompts = irodori.state().prompts();
    let (pid_2, graph_2) = prompts.last().unwrap();
    let up_name = graph_2["ref_load"]["inputs"]["files"]["__value__"][0]
        .as_str()
        .unwrap()
        .trim_start_matches("voice-desk/");
    assert!(
        !irodori.state().has_history(pid_2),
        "instance 2 prompt history wiped from shared ComfyUI"
    );
    assert_eq!(
        irodori
            .state()
            .input_file("irodori_references/voice-desk", up_name)
            .as_deref(),
        Some(voice_desk::audio::silent_wav().as_slice()),
        "instance 2 uploaded reference blanked in shared ComfyUI"
    );
}
