use super::{MP3, StatusCode, TestApp, json_reply, multipart};
#[cfg(feature = "tinyasr")]
use anyhow::Context;

async fn reserve(app: &TestApp, model: &str) -> anyhow::Result<reqwest::Response> {
    Ok(app
        .client
        .post(app.url("/transcribe/jobs"))
        .form(&[("model", model)])
        .send()
        .await?)
}

async fn upload(app: &TestApp, path: &str, models: &[&str]) -> anyhow::Result<reqwest::Response> {
    let mut form =
        multipart::Form::new().part("file", multipart::Part::bytes(MP3).file_name("lesson.mp3"));
    for model in models {
        form = form.text("model", (*model).to_owned());
    }
    Ok(app
        .client
        .post(app.url(path))
        .multipart(form)
        .send()
        .await?)
}

async fn assert_no_dictation(app: &TestApp) {
    assert!(
        app.wit
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.url.path() != "/dictation")
    );
}

#[tokio::test]
async fn invalid_or_unavailable_models_never_fall_back_to_wit() -> anyhow::Result<()> {
    let app = TestApp::start().await?;
    let duplicate = app
        .client
        .post(app.url("/transcribe/jobs"))
        .form(&[("model", "wit"), ("model", "tinyasr")])
        .send()
        .await?;
    assert_eq!(duplicate.status(), StatusCode::BAD_REQUEST);
    for (model, status) in [
        ("tinyasr", StatusCode::SERVICE_UNAVAILABLE),
        ("unknown", StatusCode::UNPROCESSABLE_ENTITY),
        ("", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        json_reply(reserve(&app, model).await?, status).await?;
        let path = app.reserve().await?;
        json_reply(upload(&app, &path, &[model]).await?, status).await?;
    }
    let path = app.reserve().await?;
    json_reply(
        upload(&app, &path, &["wit", "tinyasr"]).await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_no_dictation(&app).await;
    app.stop().await
}

#[cfg(not(feature = "tinyasr"))]
#[tokio::test]
async fn wit_only_build_omits_tinyasr_from_the_picker_and_help() -> anyhow::Result<()> {
    let app = TestApp::start().await?;
    let page = app
        .client
        .get(app.url("/transcribe"))
        .send()
        .await?
        .text()
        .await?;
    assert!(page.contains("Wit.ai"));
    assert!(!page.contains("TinyASR"));
    assert!(!page.contains("value=\"tinyasr\""));
    app.stop().await
}

#[tokio::test]
async fn queued_tinyasr_does_not_block_wit_or_take_another_tools_slot() -> anyhow::Result<()> {
    use arlang_tools::queue::{Queue, Status};
    fn submit<T: Send + Sync + 'static>(queue: &Queue<T>, ip: u8, engine: &str) -> Status<T> {
        let id = queue.reserve(Some([192, 0, 2, ip].into()), None).unwrap();
        queue
            .begin_upload(&id)
            .unwrap()
            .with_engine(engine)
            .submit(|_| std::future::pending())
            .unwrap();
        queue.watch(&id).unwrap().status()
    }
    let app = TestApp::start().await?;
    let queue = &app.transcription.queue;
    assert!(matches!(
        submit(queue, 1, "tinyasr"),
        Status::Running { .. }
    ));
    assert!(matches!(
        submit(queue, 2, "tinyasr"),
        Status::Waiting { .. }
    ));
    assert!(matches!(submit(queue, 3, "wit"), Status::Running { .. }));
    assert!(matches!(submit(queue, 4, "wit"), Status::Running { .. }));
    assert!(matches!(submit(queue, 5, "wit"), Status::Waiting { .. }));
    assert!(matches!(
        submit(&app.ocr.queue, 6, "drive"),
        Status::Running { .. }
    ));
    assert!(matches!(
        submit(&app.ocr.queue, 7, "drive"),
        Status::Waiting { .. }
    ));
    app.stop().await
}

#[cfg(feature = "tinyasr")]
#[tokio::test]
async fn missing_and_damaged_models_remain_untouched() -> anyhow::Result<()> {
    let app = TestApp::start().await?;
    let cache = tempfile::tempdir()?;
    let initialize = || app.transcription.initialize_tinyasr(cache.path());
    assert!(initialize().await.is_err());
    let folder = cache.path().join("tinyasr");
    std::fs::create_dir(&folder)?;
    let file = folder.join("ar.tzf.gz");
    std::fs::write(&file, b"damaged")?;
    assert!(initialize().await.is_err());
    assert_eq!(std::fs::read(file)?, b"damaged");
    json_reply(
        reserve(&app, "tinyasr").await?,
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await?;
    app.stop().await
}

#[cfg(feature = "tinyasr")]
#[tokio::test]
#[ignore = "requires pinned TinyASR models"]
async fn provisioning_and_loading_reject_a_mutable_cache() -> anyhow::Result<()> {
    let cache = tempfile::tempdir()?;
    let folder = cache.path().join("tinyasr");
    std::fs::create_dir(&folder)?;
    let original = std::path::PathBuf::from(
        std::env::var_os("TINYASR_MODEL_CACHE").context("set TINYASR_MODEL_CACHE")?,
    )
    .join("tinyasr");
    for name in ["ar.tzf.gz", "silero_vad.onnx.gz"] {
        std::fs::copy(original.join(name), folder.join(name))?;
    }
    std::fs::write(folder.join("ar.tzf.gz.tafrigh.json"), b"{}")?;
    let check = std::process::Command::new("sh")
        .arg("deploy/tinyasr-models.sh")
        .arg(cache.path())
        .output()?;
    assert!(!check.status.success());
    let app = TestApp::start().await?;
    assert!(
        app.transcription
            .initialize_tinyasr(cache.path())
            .await
            .is_err()
    );
    std::fs::remove_file(folder.join("ar.tzf.gz.tafrigh.json"))?;
    let vad = folder.join("silero_vad.onnx.gz");
    let mut damaged = std::fs::read(&vad)?;
    damaged[0] ^= 1;
    std::fs::write(&vad, &damaged)?;
    assert!(
        app.transcription
            .initialize_tinyasr(cache.path())
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(vad)?, damaged);
    app.stop().await
}

#[cfg(feature = "tinyasr")]
async fn local_app() -> anyhow::Result<TestApp> {
    let app = TestApp::start().await?;
    let cache = std::env::var_os("TINYASR_MODEL_CACHE").context("set TINYASR_MODEL_CACHE")?;
    app.transcription
        .initialize_tinyasr(std::path::Path::new(&cache))
        .await?;
    Ok(app)
}

#[cfg(feature = "tinyasr")]
async fn local_upload(app: &TestApp) -> anyhow::Result<String> {
    let reservation = json_reply(reserve(app, "tinyasr").await?, StatusCode::OK).await?;
    Ok(reservation["upload"]
        .as_str()
        .context("missing upload")?
        .to_owned())
}

#[cfg(feature = "tinyasr")]
#[tokio::test]
#[ignore = "requires pinned TinyASR models"]
async fn local_reservation_keeps_audio_private_and_produces_timed_arabic() -> anyhow::Result<()> {
    let app = local_app().await?;
    for models in [&["wit"][..], &["tinyasr", "wit"], &["tinyasr", "tinyasr"]] {
        let path = local_upload(&app).await?;
        json_reply(
            upload(&app, &path, models).await?,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
    }
    let path = local_upload(&app).await?;
    assert_eq!(
        app.upload(&path, "lesson.mp3", MP3, Some("en"))
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    let path = local_upload(&app).await?;
    let job = path.strip_suffix("/audio").unwrap();
    let page = || app.client.get(app.url(job));
    let pending = page().send().await?.text().await?;
    assert!(pending.contains("على خادمنا باستخدام TinyASR"));
    let queue = &app.transcription.queue;
    let blocker = queue.reserve(Some("192.0.2.2".parse()?), None).unwrap();
    let (finish, wait) = tokio::sync::oneshot::channel::<()>();
    queue
        .begin_upload(&blocker)
        .unwrap()
        .with_engine("tinyasr")
        .submit(|_| async move {
            wait.await?;
            anyhow::bail!("test slot released")
        })
        .unwrap();
    let sample = include_bytes!("../../src/app/samples/fajr.mp3");
    // Losing the multipart selection must keep the reservation's local engine.
    json_reply(
        app.upload(&path, "fajr.mp3", sample, None).await?,
        StatusCode::OK,
    )
    .await?;
    let id = job.rsplit('/').next().unwrap().parse()?;
    assert!(matches!(
        queue.watch(&id).unwrap().status(),
        super::Status::Waiting { position: 1 }
    ));
    finish.send(()).unwrap();
    app.wait_until_done(job).await?;
    let page = page().send().await?.text().await?;
    assert!(page.contains("data-model=\"TinyASR\""));
    let mut outputs = Vec::new();
    for ext in ["txt", "srt"] {
        let response = app
            .client
            .get(app.url(&format!("{job}/transcript.{ext}")))
            .send()
            .await?
            .error_for_status()?;
        let body = response.text().await?;
        assert!(
            body.contains("صلاة الفجر") && body.contains("المصحف"),
            "{body}"
        );
        outputs.push(body);
    }
    let mut end = 0;
    let mut words = Vec::new();
    for cue in outputs[1].trim().split("\n\n") {
        let mut lines = cue.lines();
        let (from, to) = lines.nth(1).unwrap().split_once(" --> ").unwrap();
        let start = super::timestamp_millis(from)?;
        if words.is_empty() {
            // The first word starts at 0.39 s in fajr.mp3, excluding chunk padding.
            assert!((90..=690).contains(&start), "first cue starts at {from}");
        }
        assert!(start >= end);
        end = super::timestamp_millis(to)?;
        assert!(end > start);
        words.extend(lines);
    }
    assert_eq!(outputs[0].trim(), words.join("\n"));
    super::assert_cues_shown(&page, &outputs[1])?;
    assert_no_dictation(&app).await;
    app.stop().await
}

#[cfg(feature = "tinyasr")]
#[tokio::test]
#[ignore = "requires pinned TinyASR models"]
async fn ten_minutes_including_silence_is_the_local_limit() -> anyhow::Result<()> {
    let app = local_app().await?;
    for format in ["mp3", "m4a"] {
        for seconds in ["601", "600"] {
            let audio = super::silent_audio(seconds, format).await?;
            let path = local_upload(&app).await?;
            let response = app
                .upload(&path, &format!("silent.{format}"), &audio, None)
                .await?;
            if seconds == "601" {
                super::assert_error(
                    response,
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "مدة التسجيل أطول من 10 دقائق.",
                )
                .await?;
            } else {
                json_reply(response, StatusCode::OK).await?;
                app.wait_until_done(path.strip_suffix("/audio").unwrap())
                    .await?;
            }
        }
    }
    // FFmpeg 6 and 7 report the same 600.192 s metadata for these 8 kHz
    // MP3s at 600 s and 600.01 s. Only the decoded sample count distinguishes them.
    let path = local_upload(&app).await?;
    let audio = super::silent_audio("600.01", "mp3").await?;
    let response = app.upload(&path, "over.mp3", &audio, None).await?;
    json_reply(response, StatusCode::OK).await?;
    let job = path.strip_suffix("/audio").unwrap();
    assert!(matches!(
        app.wait_until_finished(job).await?,
        super::Status::Failed
    ));
    let page = app.client.get(app.url(job)).send().await?.text().await?;
    assert!(page.contains("مدة التسجيل أطول من 10 دقائق."));
    super::assert_missing_downloads(&app, job).await?;
    assert_no_dictation(&app).await;
    app.stop().await
}
