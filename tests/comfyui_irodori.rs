//! Integration tests for the pure Rust `ComfyUI` Irodori-TTS backend:
//! reference upload, multiple candidates, cancellation (`/interrupt`), `/free`,
//! WebSocket + HTTP `/history/{id}` fallback (`comfy-router` mode), and disconnect/error recovery.
#![allow(clippy::unwrap_used)]

#[path = "support/mock_comfyui.rs"]
mod mock_comfyui;

use std::time::{Duration, Instant};

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use mock_comfyui::{MockComfyConfig, MockComfyUi};
use serde_json::{Value, json};
use tower::ServiceExt;
use voice_desk::{AppState, Config, app, engine::Engine};

struct Harness {
    _dir: tempfile::TempDir,
    state: AppState,
    comfy: MockComfyUi,
}

impl Harness {
    async fn start(config: MockComfyConfig) -> Self {
        Self::start_with_cleanup(config, false).await
    }

    async fn start_with_cleanup(config: MockComfyConfig, clean_comfyui: bool) -> Self {
        let comfy = MockComfyUi::start_with_config(config).await;
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(Config {
            data_dir: dir.path().join("data"),
            legacy_dictionary: dir.path().join("reading_dictionary.json"),
            engine: Engine::with_clean_comfyui(comfy.url(), clean_comfyui),
            irodori_enabled: true,
            mio_tts_url: None,
        })
        .unwrap();
        Self {
            _dir: dir,
            state,
            comfy,
        }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> Response {
        let mut req = Request::builder().method(method).uri(uri);
        let payload = match body {
            Some(v) => {
                req = req.header(header::CONTENT_TYPE, "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        app(self.state.clone())
            .oneshot(req.body(payload).unwrap())
            .await
            .unwrap()
    }

    async fn upload_ref(&self, filename: &str, bytes: &[u8]) -> i64 {
        let boundary = "TESTBOUNDARY";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let req = Request::post("/api/references")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        let resp = app(self.state.clone()).oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "reference upload succeeded");
        let parsed = json_body(resp).await;
        parsed["id"].as_i64().unwrap()
    }
}

async fn json_body(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

#[tokio::test]
async fn uploads_multiple_references_in_order_and_generates_multi_candidates_via_comfyui() {
    let h = Harness::start(MockComfyConfig {
        enable_ws: true,
        has_cuda: true,
        delay: Duration::ZERO,
    })
    .await;

    let ref_1 = h.upload_ref("first.m4a", b"FIRST-REF-BYTES").await;
    let ref_2 = h.upload_ref("second.wav", b"SECOND-REF-BYTES").await;

    let resp = h
        .call(
            "POST",
            "/api/generate",
            Some(json!({
                "mode": "both",
                "model": "Aratako/Irodori-TTS-v4.1-Small-MF",
                "caption": "落ち着いた声",
                "text": "複数候補のテストです。",
                "reference_ids": [ref_1, ref_2],
                "num_candidates": 3,
                "seed": "100",
                "duration_scale": 1.15
            })),
        )
        .await;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "multi-candidate generation ok"
    );
    let body = json_body(resp).await;
    let gens = body["generations"].as_array().unwrap();
    assert_eq!(gens.len(), 3, "3 candidates returned");

    // Verify uploaded references went to irodori_references/voice-desk in exact order.
    let uploads = h.comfy.state().uploads();
    assert_eq!(uploads.len(), 2, "2 references uploaded to ComfyUI");
    assert_eq!(
        uploads[0].subfolder, "irodori_references/voice-desk",
        "first subfolder"
    );
    assert_eq!(uploads[0].bytes, b"FIRST-REF-BYTES", "first bytes match");
    assert!(
        std::path::Path::new(&uploads[0].name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("m4a")),
        "{}",
        uploads[0].name
    );
    assert_eq!(
        uploads[1].subfolder, "irodori_references/voice-desk",
        "second subfolder"
    );
    assert_eq!(uploads[1].bytes, b"SECOND-REF-BYTES", "second bytes match");
    assert!(
        std::path::Path::new(&uploads[1].name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav")),
        "{}",
        uploads[1].name
    );

    // Verify a single ComfyUI prompt carried a canonical UUID prompt_id, all 3 candidates, and ref_load.
    let prompts = h.comfy.state().prompts();
    assert_eq!(prompts.len(), 1, "all 3 candidates bundled in 1 prompt");
    let (prompt_id, graph) = &prompts[0];
    assert_eq!(prompt_id.len(), 36, "canonical UUID prompt_id: {prompt_id}");
    assert!(uuid::Uuid::parse_str(prompt_id).is_ok(), "{prompt_id}");
    assert_eq!(
        graph["ref_load"]["inputs"]["files"],
        json!({"__value__": [
            format!("voice-desk/{}", uploads[0].name),
            format!("voice-desk/{}", uploads[1].name)
        ]}),
        "reference files wrapped in __value__ preserve order"
    );
    assert_eq!(
        graph["gen_0"]["inputs"]["mode"], "text_caption_reference",
        "both mode maps to text_caption_reference"
    );
    assert_eq!(
        graph["gen_0"]["inputs"]["model_name"], "Irodori-TTS-v4.1-Small-MF",
        "MF model name mapped"
    );
    assert_eq!(
        graph["gen_0"]["inputs"]["steps"], 4,
        "MF defaults to 4 steps"
    );
    assert_eq!(graph["gen_0"]["inputs"]["seed"], 100, "candidate 0 seed");
    assert_eq!(graph["gen_1"]["inputs"]["seed"], 101, "candidate 1 seed");
    assert_eq!(graph["gen_2"]["inputs"]["seed"], 102, "candidate 2 seed");
    assert_eq!(
        graph["gen_0"]["inputs"]["duration_scale"], 1.15,
        "duration_scale forwarded"
    );
    assert_eq!(
        graph["save_0"]["class_type"], "PreviewAudio",
        "uses PreviewAudio so ComfyUI output/ is never written"
    );
    assert!(
        h.comfy.state().has_history(prompt_id),
        "default clean_comfyui=false preserves ComfyUI history"
    );
}

#[tokio::test]
async fn works_without_websocket_via_history_polling_like_comfy_router() {
    let h = Harness::start(MockComfyConfig {
        enable_ws: false,
        has_cuda: true,
        delay: Duration::from_millis(50),
    })
    .await;

    for (mode, caption) in [("design", "元気な声"), ("design", ""), ("auto", "")] {
        let resp = h
            .call(
                "POST",
                "/api/generate",
                Some(json!({
                    "mode": mode,
                    "caption": caption,
                    "text": "ルーター経由テスト"
                })),
            )
            .await;
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "mode={mode} caption={caption:?}"
        );
        let body = json_body(resp).await;
        assert_eq!(
            body["generations"].as_array().unwrap().len(),
            1,
            "single candidate generated"
        );
    }

    let prompts = h.comfy.state().prompts();
    assert_eq!(
        prompts[0].1["gen_0"]["inputs"]["mode"], "text_caption",
        "design with caption uses text_caption"
    );
    assert_eq!(
        prompts[1].1["gen_0"]["inputs"]["mode"], "text",
        "design with empty caption falls back to text"
    );
    assert_eq!(
        prompts[2].1["gen_0"]["inputs"]["mode"], "text",
        "auto uses text"
    );
}

#[tokio::test]
async fn canceling_a_running_take_sends_interrupt_with_prompt_id_to_comfyui() {
    let h = Harness::start(MockComfyConfig {
        enable_ws: false,
        has_cuda: true,
        delay: Duration::from_secs(3),
    })
    .await;
    h.state.start_queue_worker();

    let created = h
        .call(
            "POST",
            "/api/jobs",
            Some(json!({
                "text": "キャンセル対象の長い生成",
                "mode": "design",
                "caption": "ゆっくり"
            })),
        )
        .await;
    assert_eq!(created.status(), StatusCode::ACCEPTED, "job accepted");
    let job = json_body(created).await;
    let take_id = job["takes"][0]["id"].as_str().unwrap().to_owned();

    // Wait until ComfyUI actually receives the prompt.
    let deadline = Instant::now() + Duration::from_secs(5);
    let submitted_prompt_id = loop {
        if let Some((pid, _)) = h.comfy.state().prompts().into_iter().next() {
            break pid;
        }
        assert!(Instant::now() < deadline, "prompt never reached ComfyUI");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    // Cancel the running take.
    let canceled = h
        .call("POST", &format!("/api/takes/{take_id}/cancel"), None)
        .await;
    assert_eq!(canceled.status(), StatusCode::OK, "cancel accepted");

    // Wait for PromptInterruptGuard's POST /interrupt to arrive at ComfyUI.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let interrupts = h.comfy.state().interrupts();
        if interrupts
            .iter()
            .any(|id| id.as_deref() == Some(submitted_prompt_id.as_str()))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected /interrupt for {submitted_prompt_id}, saw {interrupts:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn unload_calls_comfyui_free_and_error_recovery_succeeds() {
    let h = Harness::start(MockComfyConfig::default()).await;

    // 1. Trigger a ComfyUI disconnect/500 failure and verify next generation succeeds.
    let failed = h
        .call("POST", "/api/generate", Some(json!({"text": "落ちる"})))
        .await;
    assert_eq!(
        failed.status(),
        StatusCode::BAD_GATEWAY,
        "disconnect returns 502"
    );

    // 2. Trigger a ComfyUI execution_error and verify trace is returned.
    let exec_err = h
        .call("POST", "/api/generate", Some(json!({"text": "失敗"})))
        .await;
    assert_eq!(
        exec_err.status(),
        StatusCode::BAD_GATEWAY,
        "execution error returns 502"
    );
    let err_body = json_body(exec_err).await;
    assert!(
        err_body["log"]
            .as_str()
            .unwrap_or_default()
            .contains("Traceback: seed"),
        "{err_body}"
    );

    // 3. Subsequent valid generation recovers cleanly.
    let recovered = h
        .call(
            "POST",
            "/api/generate",
            Some(json!({"text": "復旧しました"})),
        )
        .await;
    assert_eq!(
        recovered.status(),
        StatusCode::OK,
        "recovery generation succeeds"
    );

    // 4. POST /api/unload invokes POST /free on ComfyUI.
    let unloaded = h.call("POST", "/api/unload", None).await;
    assert_eq!(unloaded.status(), StatusCode::OK, "unload succeeds");
    assert_eq!(h.comfy.state().free_count(), 1, "ComfyUI /free called once");
}

#[tokio::test]
async fn clean_comfyui_deletes_history_and_blanks_references_on_success_error_and_cancel() {
    let h = Harness::start_with_cleanup(
        MockComfyConfig {
            enable_ws: true,
            has_cuda: true,
            delay: Duration::ZERO,
        },
        true,
    )
    .await;
    let ref_id = h.upload_ref("secret.wav", b"SECRET-R18-VOICE-BYTES").await;
    assert_clean_comfyui_success_and_error(&h, ref_id).await;
    assert_clean_comfyui_cancellation(&h, ref_id).await;
}

async fn assert_clean_comfyui_success_and_error(h: &Harness, ref_id: i64) {
    let blank_wav = voice_desk::audio::silent_wav();
    let ok_resp = h
        .call(
            "POST",
            "/api/generate",
            Some(json!({
                "mode": "clone",
                "text": "クリーンアップ成功テスト",
                "reference_ids": [ref_id]
            })),
        )
        .await;
    assert_eq!(ok_resp.status(), StatusCode::OK, "clean generation ok");
    let deterministic = voice_desk::engine::reference_upload_name(b"SECRET-R18-VOICE-BYTES", "wav");
    let first_upload_name = h.comfy.state().uploads()[0].name.clone();
    assert_ne!(
        first_upload_name, deterministic,
        "clean_comfyui uses random non-content-hash upload name"
    );
    let first_pid = h.comfy.state().prompts()[0].0.clone();
    assert!(
        !h.comfy.state().has_history(&first_pid),
        "history entry deleted after successful generation"
    );
    assert_eq!(
        h.comfy
            .state()
            .input_file("irodori_references/voice-desk", &first_upload_name)
            .as_deref(),
        Some(blank_wav.as_slice()),
        "uploaded reference overwritten with silent WAV on success"
    );

    let err_resp = h
        .call(
            "POST",
            "/api/generate",
            Some(json!({
                "mode": "clone",
                "text": "失敗",
                "reference_ids": [ref_id]
            })),
        )
        .await;
    assert_eq!(
        err_resp.status(),
        StatusCode::BAD_GATEWAY,
        "execution error returns 502"
    );
    let err_pid = h.comfy.state().prompts()[1].0.clone();
    let err_upload_name =
        h.comfy.state().prompts()[1].1["ref_load"]["inputs"]["files"]["__value__"][0]
            .as_str()
            .unwrap()
            .trim_start_matches("voice-desk/")
            .to_owned();
    assert!(
        !h.comfy.state().has_history(&err_pid),
        "history entry deleted after execution error"
    );
    assert_eq!(
        h.comfy
            .state()
            .input_file("irodori_references/voice-desk", &err_upload_name)
            .as_deref(),
        Some(blank_wav.as_slice()),
        "uploaded reference overwritten with silent WAV on error"
    );
}

async fn assert_clean_comfyui_cancellation(h: &Harness, ref_id: i64) {
    let blank_wav = voice_desk::audio::silent_wav();
    h.state.start_queue_worker();
    let created = h
        .call(
            "POST",
            "/api/jobs",
            Some(json!({
                "mode": "clone",
                "text": "ゆっくり",
                "reference_ids": [ref_id]
            })),
        )
        .await;
    assert_eq!(created.status(), StatusCode::ACCEPTED, "job accepted");
    let take_id = json_body(created).await["takes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let deadline = Instant::now() + Duration::from_secs(5);
    let (cancel_pid, cancel_upload_name) = loop {
        let prompts = h.comfy.state().prompts();
        if prompts.len() >= 3 {
            let (pid, graph) = &prompts[2];
            let uname = graph["ref_load"]["inputs"]["files"]["__value__"][0]
                .as_str()
                .unwrap()
                .trim_start_matches("voice-desk/")
                .to_owned();
            break (pid.clone(), uname);
        }
        assert!(
            Instant::now() < deadline,
            "cancel target prompt never reached ComfyUI"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    let canceled = h
        .call("POST", &format!("/api/takes/{take_id}/cancel"), None)
        .await;
    assert_eq!(canceled.status(), StatusCode::OK, "cancel accepted");

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let wiped_history = h
            .comfy
            .state()
            .deleted_history()
            .iter()
            .any(|id| id == &cancel_pid)
            && !h.comfy.state().has_history(&cancel_pid);
        let wiped_input = h
            .comfy
            .state()
            .input_file("irodori_references/voice-desk", &cancel_upload_name)
            .as_deref()
            == Some(blank_wav.as_slice());
        if wiped_history && wiped_input {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "canceled prompt traces were not wiped: history_wiped={wiped_history} input_wiped={wiped_input}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
