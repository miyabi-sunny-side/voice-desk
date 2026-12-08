//! Real-browser tests against the compiled `voice-desk` binary.
//!
//! One `chrome-headless-shell` browser and one `voice-desk` server are shared across tests;
//! each test runs in its own isolated `BrowserContext` (up to `CONCURRENCY` in parallel).
//! Set `CHROME_CDP_URL=ws://...` to reuse an already running `chrome-headless-shell`.

#[path = "support/browser.rs"]
mod browser;
#[path = "support/cdp.rs"]
mod cdp;
#[path = "support/mock_comfyui.rs"]
mod mock_comfyui;
#[path = "support/mock_miotts.rs"]
mod mock_miotts;

use std::{
    future::Future,
    pin::Pin,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use browser::{Browser, Page, free_port};
use mock_comfyui::MockComfyUi;
use mock_miotts::MockMioTts;
use tokio::sync::Semaphore;

/// Maximum number of concurrent `BrowserContext`s sharing the single browser process.
const CONCURRENCY: usize = 4;

type Run = Pin<Box<dyn Future<Output = ()> + Send>>;
type Test = (&'static str, fn(Arc<Page>, Arc<String>) -> Run);

macro_rules! test {
    ($title:literal, $test:ident) => {
        ($title, |page, base| Box::pin($test(page, base)))
    };
}

const TESTS: &[Test] = &[
    test!(
        "desktop dark (Sumi) renders all 6 routes with zero horizontal overflow",
        desktop_dark_routes
    ),
    test!(
        "desktop light (Kinari) renders workbench cleanly",
        desktop_light_workbench
    ),
    test!(
        "mobile 320px renders key routes with zero horizontal overflow",
        mobile_320_routes
    ),
    test!(
        "workbench separates model families and unchecks the last model checkbox cleanly",
        workbench_families_and_checkboxes
    ),
];

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

async fn start_server(irodori_url: &str, mio_url: &str) -> (ChildGuard, tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("create temporary server dir");
    let port = free_port();
    let config_path = dir.path().join("config.yaml");
    let state_dir = dir.path().join("state");
    std::fs::write(
        &config_path,
        format!(
            "port: {port}\nengines:\n  irodori:\n    url: {irodori_url}\n  mio-tts:\n    url: {mio_url}\n"
        ),
    )
    .expect("write test config.yaml");
    let child = Command::new(env!("CARGO_BIN_EXE_voice-desk"))
        .args([
            "--config",
            config_path.to_str().expect("UTF-8 config path"),
            "--state",
            state_dir.to_str().expect("UTF-8 state path"),
        ])
        .env("LOG_LEVEL", "off")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn voice-desk binary");
    let guard = ChildGuard(child);
    let base = format!("http://127.0.0.1:{port}");
    let http = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(resp) = http.get(format!("{base}/healthz")).send().await
            && resp.status().is_success()
        {
            break;
        }
        assert!(Instant::now() < deadline, "voice-desk did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    (guard, dir, base)
}

async fn desktop_dark_routes(page: Arc<Page>, base: Arc<String>) {
    page.viewport(1280, 800).await;
    for (path, label) in [
        ("/", "workbench"),
        ("/scripts", "scripts"),
        ("/voices", "voices"),
        ("/dictionary", "dictionary"),
        ("/history", "history"),
        ("/settings", "settings"),
    ] {
        page.goto(&format!("{base}{path}")).await;
        page.eval("document.documentElement.dataset.theme = 'dark'; return true;")
            .await;
        page.until(
            "return document.title.includes('voice-desk') && document.querySelector('main') !== null;",
            label,
        )
        .await;
        let overflow = page
            .eval("return document.documentElement.scrollWidth - window.innerWidth;")
            .await
            .as_f64()
            .unwrap_or(999.0);
        assert!(
            overflow <= 1.0,
            "desktop horizontal overflow on {path}: {overflow}px"
        );
        page.shot(&format!("desktop-dark-{label}")).await;
    }
}

async fn desktop_light_workbench(page: Arc<Page>, base: Arc<String>) {
    page.viewport(1280, 800).await;
    page.goto(&format!("{base}/")).await;
    page.eval("document.documentElement.dataset.theme = 'light'; return true;")
        .await;
    page.until(
        "return document.title.includes('voice-desk') && document.querySelector('main') !== null;",
        "desktop-light-workbench",
    )
    .await;
    let overflow = page
        .eval("return document.documentElement.scrollWidth - window.innerWidth;")
        .await
        .as_f64()
        .unwrap_or(999.0);
    assert!(
        overflow <= 1.0,
        "desktop light horizontal overflow on /: {overflow}px"
    );
    page.shot("desktop-light-workbench").await;
}

async fn mobile_320_routes(page: Arc<Page>, base: Arc<String>) {
    page.viewport(320, 640).await;
    for (path, label) in [
        ("/", "workbench"),
        ("/scripts", "scripts"),
        ("/voices", "voices"),
    ] {
        page.goto(&format!("{base}{path}")).await;
        page.eval("document.documentElement.dataset.theme = 'dark'; return true;")
            .await;
        page.until(
            "return document.querySelector('main') !== null;",
            &format!("mobile-{label}"),
        )
        .await;
        let overflow = page
            .eval("return document.documentElement.scrollWidth - window.innerWidth;")
            .await
            .as_f64()
            .unwrap_or(999.0);
        assert!(
            overflow <= 1.0,
            "mobile 320px horizontal overflow on {path}: {overflow}px"
        );
        page.shot(&format!("mobile-dark-{label}")).await;
    }
}

async fn workbench_families_and_checkboxes(page: Arc<Page>, base: Arc<String>) {
    page.viewport(1280, 800).await;
    page.goto(&format!("{base}/")).await;
    page.eval("document.documentElement.dataset.theme = 'dark'; return true;")
        .await;
    page.until(
        "return document.querySelectorAll('.family-bar [role=\"tab\"]').length === 3 && document.querySelectorAll('.model-picker input[type=\"checkbox\"]').length >= 2;",
        "workbench-family-tabs-ready",
    )
    .await;

    // 1. Verify initial tab is Irodori v5 and first checkbox is checked.
    let initial = page
        .eval(
            r"
            const v5 = document.getElementById('family-tab-irodori-v5');
            const boxes = Array.from(document.querySelectorAll('.model-picker input[type=checkbox]'));
            return {
                v5Selected: v5?.getAttribute('aria-selected'),
                checkedCount: boxes.filter((b) => b.checked).length,
                firstChecked: boxes[0]?.checked ?? false,
            };
            ",
        )
        .await;
    assert_eq!(
        initial["v5Selected"].as_str(),
        Some("true"),
        "initial active family tab must be Irodori v5"
    );
    assert_eq!(
        initial["checkedCount"].as_u64(),
        Some(1),
        "exactly one model checkbox must be checked initially"
    );
    assert_eq!(
        initial["firstChecked"].as_bool(),
        Some(true),
        "first available v5 model checkbox must be checked initially"
    );
    page.shot("desktop-dark-v5").await;

    // 2. Uncheck the ONLY selected checkbox: it must stay unchecked (no auto re-check) and disable submit.
    page.eval(
        r"
        const first = document.querySelector('.model-picker input[type=checkbox]');
        first.click();
        return true;
        ",
    )
    .await;
    page.until(
        "return Array.from(document.querySelectorAll('.model-picker input[type=checkbox]')).every((b) => !b.checked) && document.querySelector('button[type=submit]')?.disabled === true;",
        "checkbox-unchecked-to-zero",
    )
    .await;
    page.shot("desktop-dark-v5-unchecked").await;

    // 3. Re-check the second model checkbox and verify DOM stays checked.
    page.eval(
        r"
        const boxes = document.querySelectorAll('.model-picker input[type=checkbox]');
        boxes[1].click();
        return true;
        ",
    )
    .await;
    page.until(
        "const boxes = document.querySelectorAll('.model-picker input[type=checkbox]'); return !boxes[0].checked && boxes[1].checked;",
        "second-checkbox-checked",
    )
    .await;

    // 4. Switch to Irodori v4.1 and MioTTS tabs and confirm URL query & dedicated controls.
    page.eval("document.getElementById('family-tab-irodori-v4').click(); return true;")
        .await;
    page.until(
        "return window.location.search === '?family=irodori-v4' && document.body.innerText.includes('絵文字を挿入（v4）') && !document.body.innerText.includes('声質（誰が話すか・Voice）');",
        "switch-to-v4",
    )
    .await;
    page.shot("desktop-dark-v4").await;

    page.eval("document.getElementById('family-tab-mio-tts').click(); return true;")
        .await;
    page.until(
        "return window.location.search === '?family=mio-tts' && document.body.innerText.includes('MioTTS プリセット') && !document.body.innerText.includes('絵文字を挿入（v4）');",
        "switch-to-mio",
    )
    .await;
    page.shot("desktop-dark-mio").await;

    let overflow = page
        .eval("return document.documentElement.scrollWidth - window.innerWidth;")
        .await
        .as_f64()
        .unwrap_or(999.0);
    assert!(
        overflow <= 1.0,
        "desktop horizontal overflow on mio-tts tab: {overflow}px"
    );
}

fn chosen(args: &[String]) -> impl Fn(&str) -> bool {
    let mut words = Vec::new();
    let mut skipped = Vec::new();
    let mut exact = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--skip" => skipped.extend(args.next().cloned()),
            "--exact" => exact = true,
            option if option.starts_with('-') => {}
            word => words.push(word.to_owned()),
        }
    }
    move |title: &str| {
        let holds = |word: &String| {
            if exact {
                title == word
            } else {
                title.contains(word.as_str())
            }
        };
        (words.is_empty() || words.iter().any(holds)) && !skipped.iter().any(holds)
    }
}

fn said(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|&said| said.to_owned()))
        .unwrap_or_default()
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let chosen = chosen(&args);
    let tests: Vec<&Test> = TESTS.iter().filter(|test| chosen(test.0)).collect();
    if args.iter().any(|arg| arg == "--list") {
        for (title, _) in &tests {
            println!("{title}: test");
        }
        return std::process::ExitCode::SUCCESS;
    }
    println!("\nrunning {} tests", tests.len());
    if tests.is_empty() {
        return std::process::ExitCode::SUCCESS;
    }

    let began = Instant::now();
    let irodori = MockComfyUi::start().await;
    let mio = MockMioTts::start().await;
    let (_server, _dir, base) = start_server(irodori.url(), mio.url()).await;
    let base = Arc::new(base);
    let browser = Arc::new(Browser::start().await);
    let limit = Arc::new(Semaphore::new(CONCURRENCY));

    let mut handles = Vec::with_capacity(tests.len());
    for &(title, test) in &tests {
        let base = Arc::clone(&base);
        let browser = Arc::clone(&browser);
        let limit = Arc::clone(&limit);
        handles.push(tokio::spawn(async move {
            let _permit = limit.acquire_owned().await.expect("acquire context permit");
            let page = Arc::new(browser.new_page().await);
            let started = Instant::now();
            let ran = tokio::spawn(test(Arc::clone(&page), base)).await;
            let took = started.elapsed().as_secs_f64();
            page.close().await;
            (title, ran, took)
        }));
    }

    let mut failed = Vec::new();
    for handle in handles {
        let (title, ran, took) = handle.await.expect("join test task");
        match ran {
            Ok(()) => println!("test {title} ... ok ({took:.2}s)"),
            Err(error) => {
                println!("test {title} ... FAILED: {}", said(&*error.into_panic()));
                failed.push(title);
            }
        }
    }

    Arc::try_unwrap(browser)
        .ok()
        .expect("all browser references released")
        .close()
        .await;
    let seconds = began.elapsed().as_secs_f64();
    if failed.is_empty() {
        println!(
            "\ntest result: ok. {} passed; 0 failed; finished in {seconds:.2}s\n",
            tests.len()
        );
        std::process::ExitCode::SUCCESS
    } else {
        println!("\nfailures:");
        for title in &failed {
            println!("    {title}");
        }
        println!(
            "\ntest result: FAILED. {} passed; {} failed; finished in {seconds:.2}s\n",
            tests.len() - failed.len(),
            failed.len()
        );
        std::process::ExitCode::from(101)
    }
}
