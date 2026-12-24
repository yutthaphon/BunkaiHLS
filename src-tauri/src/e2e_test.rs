use crate::preview_server::{
    bridge_audio_for_player, start_or_switch_preview_server, PreviewServerState,
};
use crate::probe::run_probe_mkv;
use crate::settings::{no_window_tokio, resolve_ffmpeg, resolve_ffprobe, AppSettings};
use crate::transcode::{
    execute_transcode_pipeline, AudioSelection, MetadataInput, ResolutionTarget,
    SubtitleSelection, TranscodeConfig, TranscodeController,
};
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn raw_http_get(port: u16, path: &str, range: Option<&str>) -> (String, String, Vec<u8>) {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect preview server");
    let mut req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(r) = range {
        req.push_str(&format!("Range: {r}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();

    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    let split = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("valid HTTP response");
    let header_str = String::from_utf8_lossy(&resp[..split]).to_string();
    let status_line = header_str.lines().next().unwrap_or("").to_string();
    let body = resp[split + 4..].to_vec();
    (status_line, header_str.to_lowercase(), body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_to_end_nvenc_hls_pipeline_and_preview_server() {
    let settings = AppSettings::default();
    let ffmpeg = resolve_ffmpeg(&settings);
    let ffprobe = resolve_ffprobe(&settings);

    let root = std::env::temp_dir().join("bunkai_e2e_test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mkv_path = root.join("sample.mkv");
    let out_dir = root.join("hls_out");
    let srt_path = root.join("eng.srt");
    let ass_path = root.join("tha.ass");
    let chap_path = root.join("chapters.txt");
    let eac3_ext_path = root.join("commentary.eac3");

    std::fs::write(
        &srt_path,
        "1\n00:00:00,500 --> 00:00:02,800\nWelcome to BunkaiHLS\n\n2\n00:00:03,200 --> 00:00:05,500\nSecond English Cue\n",
    )
    .unwrap();
    std::fs::write(
        &ass_path,
        "[Script Info]\nTitle: Thai Test\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Noto Sans Thai,54,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,30,30,45,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.50,0:00:03.00,Default,,0,0,0,,{\\i1}สวัสดีครับ{\\i0} BunkaiHLS\nDialogue: 0,0:00:03.20,0:00:05.60,Default,,0,0,0,,ทดสอบซับไตเติ้ลภาษาไทย\n",
    )
    .unwrap();
    std::fs::write(
        &chap_path,
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=3000\ntitle=Intro\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=3000\nEND=6000\ntitle=Main Episode\n",
    )
    .unwrap();

    // Synthesize multi-track MKV (1080p 24fps H.264, jpn 5.1 eac3, tha 2.0 flac, eng srt, tha ass, 2 chapters)
    let synth_status = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=6:size=1920x1080:rate=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=6:sample_rate=48000",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=660:duration=6:sample_rate=48000",
                "-i",
                &srt_path.to_string_lossy(),
                "-i",
                &ass_path.to_string_lossy(),
                "-i",
                &chap_path.to_string_lossy(),
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-map",
                "2:a:0",
                "-map",
                "3:s:0",
                "-map",
                "4:s:0",
                "-map_metadata",
                "5",
                "-map_chapters",
                "5",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a:0",
                "eac3",
                "-ac:a:0",
                "6",
                "-b:a:0",
                "384k",
                "-metadata:s:a:0",
                "language=jpn",
                "-metadata:s:a:0",
                "title=Japanese 5.1 E-AC-3",
                "-c:a:1",
                "flac",
                "-ac:a:1",
                "2",
                "-metadata:s:a:1",
                "language=tha",
                "-metadata:s:a:1",
                "title=Thai Stereo FLAC",
                "-c:s:0",
                "srt",
                "-metadata:s:s:0",
                "language=eng",
                "-metadata:s:s:0",
                "title=English",
                "-c:s:1",
                "ass",
                "-metadata:s:s:1",
                "language=tha",
                "-metadata:s:s:1",
                "title=Thai Styled",
                &mkv_path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("spawn synth ffmpeg");
    assert!(
        synth_status.status.success(),
        "synth MKV failed: {}",
        String::from_utf8_lossy(&synth_status.stderr)
    );

    // Also synthesize standalone E-AC-3 file to test Player audio bridge
    let eac3_out = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=523:duration=3:sample_rate=48000",
                "-c:a",
                "eac3",
                "-ac",
                "6",
                "-b:a",
                "384k",
                &eac3_ext_path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("synth eac3");
    assert!(eac3_out.status.success());

    // 1. Probe MKV
    let probe = run_probe_mkv(&settings, &mkv_path.to_string_lossy())
        .await
        .expect("probe_mkv should succeed");
    assert_eq!(probe.video.width, 1920);
    assert_eq!(probe.video.height, 1080);
    assert!(probe.video.hwdecode_compatible);
    assert_eq!(probe.audio_tracks.len(), 2);
    assert!(probe.audio_tracks[0].needs_transcode);
    assert!(probe.audio_tracks[1].needs_transcode);
    assert_eq!(probe.subtitle_tracks.len(), 2);
    assert_eq!(probe.subtitle_tracks[0].kind, "text");
    assert!(probe.subtitle_tracks[1].is_ass);
    assert_eq!(probe.chapters.len(), 2);
    assert!(probe.skip_intro.is_some());

    // 2. Transcode 1080p + 720p with NVENC + multi-audio + multi-sub
    let config = TranscodeConfig {
        input_path: mkv_path.to_string_lossy().to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![
            ResolutionTarget {
                label: "1080p".to_string(),
                height: 1080,
                bitrate_kbps: 4500,
                maxrate_kbps: 5600,
                bufsize_kbps: 9000,
            },
            ResolutionTarget {
                label: "720p".to_string(),
                height: 720,
                bitrate_kbps: 2500,
                maxrate_kbps: 3100,
                bufsize_kbps: 5000,
            },
        ],
        video_codec: "h264".to_string(),
        use_nvenc: true,
        nvenc_preset: "p4".to_string(),
        segment_duration: 2,
        audio_tracks: probe
            .audio_tracks
            .iter()
            .enumerate()
            .map(|(i, a)| AudioSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(a.stream_index),
                audio_ordinal: Some(a.audio_ordinal),
                source_path: None,
                name: a.title.clone(),
                language: a.language.clone(),
                is_default: i == 0,
                target_codec: "aac".to_string(),
                target_channels: a.recommended_channels,
                bitrate_kbps: a.recommended_bitrate_kbps,
            })
            .collect(),
        subtitle_tracks: probe
            .subtitle_tracks
            .iter()
            .enumerate()
            .map(|(i, s)| SubtitleSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(s.stream_index),
                source_path: None,
                name: s.title.clone(),
                language: s.language.clone(),
                is_default: i == 0,
                is_forced: false,
                is_ass: s.is_ass,
                preserve_ass: true,
                kind: s.kind.clone(),
            })
            .collect(),
        metadata_override: MetadataInput {
            title: "E2E Test Episode".to_string(),
            chapters: probe.chapters.clone(),
            skip_intro: probe.skip_intro.clone(),
            skip_outro: None,
        },
        clip_start_sec: None,
        clip_duration_sec: None,
        generate_thumbnails: true,
        extract_fonts: true,
        encrypt_aes128: false,
        aes128_key_url: String::new(),
        stealth_mode: false,
        generate_poster: true,
        hdr_to_sdr: false,
        normalize_audio: false,
        loudness_target_lufs: -14.0,
        dynamic_stealth_secret: false,
        logo_overlay: None,
        forensic_watermark: String::new(),
    };

    let ctrl = TranscodeController::default();
    let summary = execute_transcode_pipeline(
        &settings,
        &config,
        &ctrl,
        |_p| {},
        |l| eprintln!("{l}"),
        |fb| eprintln!("[FALLBACK] {fb}"),
    )
    .await
    .expect("transcode pipeline should succeed");

    println!("E2E encoder used: {}", summary.encoder_used);
    assert_eq!(summary.video_count, 2);
    assert_eq!(summary.audio_count, 2);
    assert_eq!(summary.subtitle_count, 2);

    // 3. Verify exact directory layout & playlists
    let must_exist: Vec<PathBuf> = vec![
        out_dir.join("master.m3u8"),
        out_dir.join("metadata.json"),
        out_dir.join("stream_0/playlist.m3u8"),
        out_dir.join("stream_0/init.mp4"),
        out_dir.join("stream_0/seg_000.m4s"),
        out_dir.join("stream_1/playlist.m3u8"),
        out_dir.join("stream_1/init.mp4"),
        out_dir.join("stream_1/seg_000.m4s"),
        out_dir.join("stream_a0/playlist.m3u8"),
        out_dir.join("stream_a0/init.mp4"),
        out_dir.join("stream_a0/seg_000.m4s"),
        out_dir.join("stream_a1/playlist.m3u8"),
        out_dir.join("stream_a1/init.mp4"),
        out_dir.join("stream_a1/seg_000.m4s"),
        out_dir.join("subtitles/eng_0/sub.vtt"),
        out_dir.join("subtitles/eng_0/playlist.m3u8"),
        out_dir.join("subtitles/tha_1/sub.vtt"),
        out_dir.join("subtitles/tha_1/sub.ass"),
        out_dir.join("subtitles/tha_1/playlist.m3u8"),
        out_dir.join("thumbnails/sprites.jpg"),
        out_dir.join("thumbnails/thumbs.vtt"),
    ];
    for p in &must_exist {
        assert!(p.exists(), "Expected output file missing: {}", p.display());
    }

    let master = std::fs::read_to_string(out_dir.join("master.m3u8")).unwrap();
    assert!(master.contains("#EXT-X-VERSION:7"));
    assert!(master.contains("AUDIO=\"audio\""));
    assert!(master.contains("SUBTITLES=\"subs\""));
    assert!(master.contains("stream_0/playlist.m3u8"));
    assert!(master.contains("stream_1/playlist.m3u8"));
    assert!(master.contains("subtitles/eng_0/playlist.m3u8"));
    assert!(master.contains("subtitles/tha_1/playlist.m3u8"));

    let tha_vtt = std::fs::read_to_string(out_dir.join("subtitles/tha_1/sub.vtt")).unwrap();
    assert!(tha_vtt.contains("WEBVTT"));
    assert!(tha_vtt.contains("ทดสอบซับไตเติ้ลภาษาไทย"));

    let meta_str = std::fs::read_to_string(out_dir.join("metadata.json")).unwrap();
    assert!(meta_str.contains("\"skip_intro\""));
    assert!(meta_str.contains("\"chapters\""));

    // 4. Verify Axum Preview Server S3 MIME types, CORS, and Byte-Range 206
    let srv_state = PreviewServerState::default();
    let info = start_or_switch_preview_server(&srv_state, &out_dir.to_string_lossy())
        .await
        .expect("start preview server");

    let (st, hdrs, body) = raw_http_get(info.port, "/hls/master.m3u8", None).await;
    assert!(st.contains("200"), "master status: {st}");
    assert!(hdrs.contains("application/vnd.apple.mpegurl"), "master mime: {hdrs}");
    assert!(hdrs.contains("access-control-allow-origin: *"), "master cors: {hdrs}");
    assert!(String::from_utf8_lossy(&body).contains("#EXT-X-VERSION:7"));

    let (st, hdrs, body) = raw_http_get(info.port, "/hls/stream_0/seg_000.m4s", Some("bytes=0-63")).await;
    assert!(st.contains("206"), "seg range status: {st}");
    assert!(hdrs.contains("video/iso.segment"), "seg mime: {hdrs}");
    assert_eq!(body.len(), 64);

    let (st, hdrs, _) = raw_http_get(info.port, "/hls/subtitles/tha_1/sub.vtt", None).await;
    assert!(st.contains("200"), "vtt status: {st}");
    assert!(hdrs.contains("text/vtt; charset=utf-8"), "vtt mime: {hdrs}");

    let (st, hdrs, _) = raw_http_get(info.port, "/hls/metadata.json", None).await;
    assert!(st.contains("200"), "json status: {st}");
    assert!(hdrs.contains("application/json; charset=utf-8"), "json mime: {hdrs}");

    // 5. Verify ffprobe reads the served live HLS master.m3u8 cleanly
    let ffprobe_live = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,width,height,codec_name",
                "-of",
                "compact",
                &info.master_url,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("ffprobe live HLS");
    assert!(
        ffprobe_live.status.success(),
        "ffprobe live HLS failed: {}",
        String::from_utf8_lossy(&ffprobe_live.stderr)
    );
    let live_out = String::from_utf8_lossy(&ffprobe_live.stdout);
    println!("Live HLS ffprobe streams:\n{live_out}");
    assert!(live_out.contains("width=1920"));
    assert!(live_out.contains("width=1280"));

    // 6. Verify multi-format Player audio bridge on E-AC-3 file
    let bridge = bridge_audio_for_player(&srv_state, &settings, &eac3_ext_path.to_string_lossy())
        .await
        .expect("audio bridge eac3->m4a");
    assert!(bridge.transcoded);
    let (bst, bhdrs, bbody) = raw_http_get(
        info.port,
        &format!("/ext-audio/{}", bridge.id),
        Some("bytes=0-31"),
    )
    .await;
    assert!(bst.contains("206"), "ext audio range status: {bst}");
    assert!(bhdrs.contains("audio/mp4"), "ext audio mime: {bhdrs}");
    assert_eq!(bbody.len(), 32);

    // Cleanup temp test folder
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn verifies_bounding_box_scaling_and_image_sub_detection() {
    use crate::probe::is_image_subtitle_codec;
    use crate::transcode::compute_scaled_dimensions;

    // 16:9 standard
    assert_eq!(compute_scaled_dimensions(1920, 1080, 1080), (1920, 1080));
    assert_eq!(compute_scaled_dimensions(1920, 1080, 720), (1280, 720));
    assert_eq!(compute_scaled_dimensions(1920, 1080, 480), (854, 480));

    // CinemaScope 2.40:1 MUST NOT upscale to 2592x1080!
    assert_eq!(compute_scaled_dimensions(1920, 800, 1080), (1920, 800));
    assert_eq!(compute_scaled_dimensions(1920, 800, 720), (1280, 534));
    assert_eq!(compute_scaled_dimensions(3840, 1608, 1080), (1920, 804));

    // Portrait 9:16
    assert_eq!(compute_scaled_dimensions(1080, 1920, 1080), (1080, 1920));
    assert_eq!(compute_scaled_dimensions(1080, 1920, 720), (720, 1280));

    // Image subtitle detection
    assert!(is_image_subtitle_codec("hdmv_pgs_subtitle"));
    assert!(is_image_subtitle_codec("dvd_subtitle"));
    assert!(is_image_subtitle_codec("dvb_subtitle"));
    assert!(is_image_subtitle_codec("xsub"));
    assert!(!is_image_subtitle_codec("ass"));
    assert!(!is_image_subtitle_codec("subrip"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_world_edge_cases_cinemascope_hi10p_pgs_multicodec() {
    use crate::transcode::save_metadata_json;

    let settings = AppSettings::default();
    let ffmpeg = resolve_ffmpeg(&settings);
    let ffprobe = resolve_ffprobe(&settings);

    let root = std::env::temp_dir().join("bunkai_torture_test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let cover_jpg = root.join("cover.jpg");
    let ass_path = root.join("tha.ass");
    let srt_win874_path = root.join("thai_legacy.srt");
    // Real-world brackets + Thai + spaces filename
    let mkv_path = root.join("[Test] ทดสอบ CinemaScope 01.mkv");
    let out_dir = root.join("hls_torture_out");
    let new_meta_dir = root.join("fresh_meta_dir");

    std::fs::write(
        &ass_path,
        "[Script Info]\nTitle: Thai ASS\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 800\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Noto Sans Thai,48,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,30,30,35,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.20,0:00:03.50,Default,,0,0,0,,ซับไทยแบบ ASS บนจอ 2.40:1\n",
    )
    .unwrap();

    let srt_utf8 = "1\r\n00:00:00,300 --> 00:00:03.200\r\nทดสอบซับไทยรหัส Windows-874 จากไฟล์ภายนอก\r\n";
    let (win874_bytes, _, _) = encoding_rs::WINDOWS_874.encode(srt_utf8);
    std::fs::write(&srt_win874_path, &win874_bytes).unwrap();

    // Generate cover image
    let cov_out = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=darkred:s=600x880:d=1",
                "-frames:v",
                "1",
                &cover_jpg.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("cover jpg");
    assert!(cov_out.status.success());

    // Synthesize torturous MKV:
    // Stream 0: mjpeg cover WITHOUT attached_pic disposition (tests static-image filter!)
    // Stream 1: 1920x800 CinemaScope 2.40:1, 23.976fps, 10-bit H.264 Hi10P (forces Tier 2!)
    // Stream 2: Blu-ray 5.1(side) E-AC-3 (jpn)
    // Stream 3: Stereo FLAC (tha)
    // Stream 4: Thai ASS subtitle
    let synth = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-i",
                &cover_jpg.to_string_lossy(),
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=4:size=1920x800:rate=24000/1001",
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=duration=4:sample_rate=48000,pan=5.1(side)|FL=c0|FR=c0|FC=c0|LFE=c0|SL=c0|SR=c0",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=520:duration=4:sample_rate=48000",
                "-i",
                &ass_path.to_string_lossy(),
                "-map",
                "0:v:0",
                "-map",
                "1:v:0",
                "-map",
                "2:a:0",
                "-map",
                "3:a:0",
                "-map",
                "4:s:0",
                "-c:v:0",
                "copy",
                "-c:v:1",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt:v:1",
                "yuv420p10le",
                "-c:a:0",
                "eac3",
                "-b:a:0",
                "384k",
                "-metadata:s:a:0",
                "language=jpn",
                "-metadata:s:a:0",
                "title=JP 5.1 Side",
                "-c:a:1",
                "flac",
                "-ac:a:1",
                "2",
                "-metadata:s:a:1",
                "language=tha",
                "-metadata:s:a:1",
                "title=TH Stereo Default",
                "-c:s:0",
                "ass",
                "-metadata:s:s:0",
                "language=tha",
                "-metadata:s:s:0",
                "title=Thai ASS",
                &mkv_path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("synth torture MKV");
    assert!(
        synth.status.success(),
        "torture MKV synth failed: {}",
        String::from_utf8_lossy(&synth.stderr)
    );

    // 1. Verify probe ignores 600x880 mjpeg cover and selects 1920x800 10-bit H.264 stream_index=1
    let probe = run_probe_mkv(&settings, &mkv_path.to_string_lossy())
        .await
        .expect("probe torture MKV");
    assert_eq!(probe.video.stream_index, 1, "must skip mjpeg cover art stream 0");
    assert_eq!(probe.video.width, 1920);
    assert_eq!(probe.video.height, 800);
    assert_eq!(probe.video.bit_depth, 10);
    assert!(!probe.video.hwdecode_compatible, "Hi10P H.264 must not claim NVDEC zero-copy");

    // 2. Transcode 1080p + 720p with EAC3 5.1 (delay_moov), Opus 2.0 (default on track 1), ASS + Win-874 SRT + skipped bitmap sub
    let config = TranscodeConfig {
        input_path: mkv_path.to_string_lossy().to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![
            ResolutionTarget {
                label: "1080p".to_string(),
                height: 1080,
                bitrate_kbps: 4000,
                maxrate_kbps: 5000,
                bufsize_kbps: 8000,
            },
            ResolutionTarget {
                label: "720p".to_string(),
                height: 720,
                bitrate_kbps: 2200,
                maxrate_kbps: 2750,
                bufsize_kbps: 4400,
            },
        ],
        video_codec: "h264".to_string(),
        use_nvenc: true,
        nvenc_preset: "p4".to_string(),
        segment_duration: 2,
        audio_tracks: vec![
            AudioSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(probe.audio_tracks[0].stream_index),
                audio_ordinal: Some(probe.audio_tracks[0].audio_ordinal),
                source_path: None,
                name: "Japanese EAC3 5.1".to_string(),
                language: "jpn".to_string(),
                is_default: false,
                target_codec: "eac3".to_string(),
                target_channels: 6,
                bitrate_kbps: 384,
            },
            AudioSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(probe.audio_tracks[1].stream_index),
                audio_ordinal: Some(probe.audio_tracks[1].audio_ordinal),
                source_path: None,
                name: "Thai Opus Default".to_string(),
                language: "tha".to_string(),
                is_default: true,
                target_codec: "opus".to_string(),
                target_channels: 2,
                bitrate_kbps: 128,
            },
        ],
        subtitle_tracks: vec![
            SubtitleSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(probe.subtitle_tracks[0].stream_index),
                source_path: None,
                name: "Thai ASS".to_string(),
                language: "tha".to_string(),
                is_default: false,
                is_forced: false,
                is_ass: true,
                preserve_ass: true,
                kind: "text".to_string(),
            },
            SubtitleSelection {
                enabled: true,
                source_type: "external".to_string(),
                stream_index: None,
                source_path: Some(srt_win874_path.to_string_lossy().to_string()),
                name: "Thai Win874 SRT".to_string(),
                language: "tha".to_string(),
                is_default: true,
                is_forced: false,
                is_ass: false,
                preserve_ass: false,
                kind: "text".to_string(),
            },
            SubtitleSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: None,
                source_path: None,
                name: "PGS Skip Test".to_string(),
                language: "eng".to_string(),
                is_default: false,
                is_forced: false,
                is_ass: false,
                preserve_ass: false,
                kind: "image".to_string(),
            },
        ],
        metadata_override: MetadataInput {
            title: "CinemaScope Hi10P Test".to_string(),
            chapters: vec![],
            skip_intro: None,
            skip_outro: None,
        },
        clip_start_sec: None,
        clip_duration_sec: None,
        generate_thumbnails: true,
        extract_fonts: true,
        encrypt_aes128: false,
        aes128_key_url: String::new(),
        stealth_mode: false,
        generate_poster: true,
        hdr_to_sdr: false,
        normalize_audio: false,
        loudness_target_lufs: -14.0,
        dynamic_stealth_secret: false,
        logo_overlay: None,
        forensic_watermark: String::new(),
    };

    let ctrl = TranscodeController::default();
    let summary = execute_transcode_pipeline(
        &settings,
        &config,
        &ctrl,
        |_p| {},
        |l| eprintln!("{l}"),
        |fb| eprintln!("[TORTURE FALLBACK] {fb}"),
    )
    .await
    .expect("torture transcode should succeed");
    println!("Torture encoder used: {}", summary.encoder_used);
    assert!(summary.encoder_used.contains("SW Decode"), "Hi10P must route through Tier 2 SW Decode → scale_cuda");
    assert_eq!(summary.subtitle_count, 2, "bitmap subtitle must be skipped");

    // Verify exact output dimensions (1920x800 and 1280x534, NOT upscaled!)
    let probe_s0 = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0:s=x",
                &out_dir.join("stream_0/playlist.m3u8").to_string_lossy(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .unwrap();
    assert_eq!(String::from_utf8_lossy(&probe_s0.stdout).trim(), "1920x800");

    let probe_s1 = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0:s=x",
                &out_dir.join("stream_1/playlist.m3u8").to_string_lossy(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .unwrap();
    assert_eq!(String::from_utf8_lossy(&probe_s1.stdout).trim(), "1280x534");

    // Verify EAC3 fMP4 & Opus fMP4 segments exist and are valid
    assert!(out_dir.join("stream_a0/init.mp4").exists());
    assert!(out_dir.join("stream_a0/seg_000.m4s").exists());
    assert!(out_dir.join("stream_a1/init.mp4").exists());
    assert!(out_dir.join("stream_a1/seg_000.m4s").exists());

    // Verify RFC 8216 strictly ONE DEFAULT=YES in AUDIO group (on Thai track)
    let master = std::fs::read_to_string(out_dir.join("master.m3u8")).unwrap();
    let audio_default_yes = master
        .lines()
        .filter(|l| l.starts_with("#EXT-X-MEDIA:TYPE=AUDIO") && l.contains("DEFAULT=YES"))
        .count();
    assert_eq!(audio_default_yes, 1, "RFC 8216 forbids multiple DEFAULT=YES audio tracks:\n{master}");
    assert!(
        master.lines().any(|l| l.contains("Thai Opus Default") && l.contains("DEFAULT=YES")),
        "Thai Opus track must be the sole DEFAULT=YES audio:\n{master}"
    );
    assert!(master.contains("RESOLUTION=1920x800"));
    assert!(master.contains("RESOLUTION=1280x534"));

    // Verify external Windows-874 Thai SRT converted cleanly to UTF-8 WebVTT
    let ext_vtt = std::fs::read_to_string(out_dir.join("subtitles/tha_1/sub.vtt")).unwrap();
    assert!(ext_vtt.contains("ทดสอบซับไทยรหัส Windows-874 จากไฟล์ภายนอก"));

    // 3. Verify Opus 5.1 Blu-ray 5.1(side) -> aformat=5.1 -mapping_family 1 AND orphan stream_1 sweep!
    let mut rerun = config.clone();
    rerun.resolutions.truncate(1); // Only 1080p (stream_0)
    rerun.audio_tracks = vec![AudioSelection {
        enabled: true,
        source_type: "embedded".to_string(),
        stream_index: Some(probe.audio_tracks[0].stream_index),
        audio_ordinal: Some(probe.audio_tracks[0].audio_ordinal),
        source_path: None,
        name: "Japanese Opus 5.1".to_string(),
        language: "jpn".to_string(),
        is_default: true,
        target_codec: "opus".to_string(),
        target_channels: 6,
        bitrate_kbps: 256,
    }];
    let rerun_sum = execute_transcode_pipeline(
        &settings,
        &rerun,
        &ctrl,
        |_p| {},
        |l| eprintln!("{l}"),
        |fb| eprintln!("[RERUN FALLBACK] {fb}"),
    )
    .await
    .expect("rerun with Opus 5.1 + 1 resolution should succeed");
    assert_eq!(rerun_sum.video_count, 1);
    assert!(!out_dir.join("stream_1").exists(), "stale stream_1/ must be swept on re-transcode");
    assert!(!out_dir.join("stream_a1").exists(), "stale stream_a1/ must be swept on re-transcode");
    assert!(out_dir.join("stream_a0/seg_000.m4s").exists());

    // 4. Verify save_metadata_json auto-creates missing output dir
    save_metadata_json(
        new_meta_dir.to_string_lossy().to_string(),
        MetadataInput {
            title: "Auto Dir Created".to_string(),
            chapters: vec![],
            skip_intro: None,
            skip_outro: None,
        },
    )
    .expect("save_metadata_json should auto-create dir");
    assert!(new_meta_dir.join("metadata.json").exists());

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn optional_real_4k_hevc10_26dub_27sub_fixture_e2e() {
    let mkv_env = std::env::var("BUNKAI_E2E_FIXTURE_MKV").unwrap_or_default();
    let mkv_str = mkv_env.trim();
    if mkv_str.is_empty() || !std::path::Path::new(mkv_str).exists() {
        eprintln!("Skipping optional 4K multi-track fixture test (set BUNKAI_E2E_FIXTURE_MKV to run)");
        return;
    }

    let settings = AppSettings::default();
    let ffprobe = resolve_ffprobe(&settings);
    let out_dir = std::env::temp_dir().join("bunkai_fixture_real_test").join("hls_out");
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).unwrap();

    // 1. Verify probe_mkv on real 2.28 GB 55-stream MKV
    let probe = run_probe_mkv(&settings, mkv_str)
        .await
        .expect("probe 4K fixture MKV");
    assert_eq!(probe.video.stream_index, 0);
    assert_eq!(probe.video.codec_name, "hevc");
    assert_eq!(probe.video.width, 3922);
    assert_eq!(probe.video.height, 2158);
    assert_eq!(probe.video.bit_depth, 10);
    assert!(probe.video.hwdecode_compatible, "HEVC 10-bit must use Zero-Copy NVDEC");
    assert_eq!(probe.audio_tracks.len(), 26);
    assert_eq!(probe.subtitle_tracks.len(), 27);
    assert_eq!(probe.chapters.len(), 7);

    let intro = probe.skip_intro.clone().expect("must detect skip_intro");
    assert!(
        (intro.start - 46.15).abs() < 0.5 && (intro.end - 76.61).abs() < 0.5,
        "skip_intro must prefer Opening chapter (46.15-76.61) over cold-open Intro, got: {intro:?}"
    );
    let outro = probe.skip_outro.clone().expect("must detect skip_outro");
    assert!((outro.start - 1296.20).abs() < 0.5, "got outro: {outro:?}");

    // 2. Transcode 45s multi-chapter clip (40s..85s covering Intro -> Opening -> Part A)
    //    All 4 ABR resolutions + ALL 26 audio dubs (AAC copy) + ALL 27 ASS subtitles (single-pass!)
    let config = TranscodeConfig {
        input_path: mkv_str.to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![
            ResolutionTarget { label: "4K 2160p".into(), height: 2160, bitrate_kbps: 14000, maxrate_kbps: 17500, bufsize_kbps: 28000 },
            ResolutionTarget { label: "1080p".into(), height: 1080, bitrate_kbps: 5000, maxrate_kbps: 6250, bufsize_kbps: 10000 },
            ResolutionTarget { label: "720p".into(), height: 720, bitrate_kbps: 2800, maxrate_kbps: 3500, bufsize_kbps: 5600 },
            ResolutionTarget { label: "480p".into(), height: 480, bitrate_kbps: 1400, maxrate_kbps: 1750, bufsize_kbps: 2800 },
        ],
        video_codec: "h264".into(),
        use_nvenc: true,
        nvenc_preset: "p4".into(),
        segment_duration: 4,
        audio_tracks: probe
            .audio_tracks
            .iter()
            .map(|a| AudioSelection {
                enabled: true,
                source_type: "embedded".into(),
                stream_index: Some(a.stream_index),
                audio_ordinal: Some(a.audio_ordinal),
                source_path: None,
                name: a.title.clone(),
                language: a.language.clone(),
                is_default: a.is_default,
                target_codec: "copy".into(),
                target_channels: a.channels,
                bitrate_kbps: 192,
            })
            .collect(),
        subtitle_tracks: probe
            .subtitle_tracks
            .iter()
            .map(|s| SubtitleSelection {
                enabled: true,
                source_type: "embedded".into(),
                stream_index: Some(s.stream_index),
                source_path: None,
                name: s.title.clone(),
                language: s.language.clone(),
                is_default: s.is_default,
                is_forced: s.is_forced,
                is_ass: s.is_ass,
                preserve_ass: true,
                kind: s.kind.clone(),
            })
            .collect(),
        metadata_override: MetadataInput {
            title: probe.title.clone(),
            chapters: probe.chapters.clone(),
            skip_intro: probe.skip_intro.clone(),
            skip_outro: probe.skip_outro.clone(),
        },
        clip_start_sec: Some(40.0),
        clip_duration_sec: Some(45.0),
        generate_thumbnails: true,
        extract_fonts: true,
        encrypt_aes128: false,
        aes128_key_url: String::new(),
        stealth_mode: false,
        generate_poster: true,
        hdr_to_sdr: false,
        normalize_audio: false,
        loudness_target_lufs: -14.0,
        dynamic_stealth_secret: false,
        logo_overlay: None,
        forensic_watermark: String::new(),
    };

    let t0 = std::time::Instant::now();
    let ctrl = TranscodeController::default();
    let summary = execute_transcode_pipeline(
        &settings,
        &config,
        &ctrl,
        |_p| {},
        |l| eprintln!("{l}"),
        |fb| eprintln!("[FIXTURE FALLBACK] {fb}"),
    )
    .await
    .expect("Fixture real 4K 26-dub 27-sub transcode must succeed");
    println!(
        "FIXTURE COMPLETE in {:.1}s | encoder={} | {}V {}A {}S",
        t0.elapsed().as_secs_f64(),
        summary.encoder_used,
        summary.video_count,
        summary.audio_count,
        summary.subtitle_count
    );
    assert!(summary.encoder_used.contains("Zero-Copy CUDA"), "must stay on Zero-Copy CUDA");
    assert_eq!(summary.video_count, 4);
    assert_eq!(summary.audio_count, 26);
    assert_eq!(summary.subtitle_count, 27);

    // Check Thai ASS + VTT content shifted into clip window [0, 45]
    let tha_vtt = std::fs::read_to_string(out_dir.join("subtitles/tha_0/sub.vtt")).unwrap();
    assert!(tha_vtt.contains("WEBVTT"));
    assert!(tha_vtt.contains("นั่นก็คือพวกเรา") || tha_vtt.contains("คุณปู่กับบาคุกันตัวใหม่"), "shifted Thai cues missing:\n{tha_vtt}");

    // Check exact bounding-box resolutions & RFC 6381 H.264 levels in master.m3u8
    let master = std::fs::read_to_string(out_dir.join("master.m3u8")).unwrap();
    assert!(master.contains("RESOLUTION=3840x2114"), "master:\n{master}");
    assert!(master.contains("RESOLUTION=1920x1056"));
    assert!(master.contains("RESOLUTION=1280x704"));
    assert!(master.contains("RESOLUTION=854x470"));
    assert!(master.contains("avc1.640033"), "4K rendition must use H.264 Level 5.1");
    assert!(master.contains("avc1.640028"), "1080p rendition must use H.264 Level 4.0");
    assert_eq!(
        master.lines().filter(|l| l.starts_with("#EXT-X-MEDIA:TYPE=AUDIO") && l.contains("DEFAULT=YES")).count(),
        1
    );

    // Ensure -t before -i clipped ALL streams (not just stream_0!) to ~45s
    for check_pl in ["stream_0/playlist.m3u8", "stream_1/playlist.m3u8", "stream_a0/playlist.m3u8"] {
        let dur_out = no_window_tokio(
            tokio::process::Command::new(&ffprobe)
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "default=nw=1:nk=1",
                    &out_dir.join(check_pl).to_string_lossy(),
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )
        .output()
        .await
        .unwrap();
        let dur_val: f64 = String::from_utf8_lossy(&dur_out.stdout).trim().parse().unwrap_or(9999.0);
        println!("Clip check {check_pl}: {dur_val:.2}s");
        assert!(dur_val > 35.0 && dur_val < 58.0, "{check_pl} duration not clipped properly: {dur_val}s");
    }

    // Verify live Axum preview server + ffprobe sees ALL 4 video, 26 audio, 27 subtitle streams
    let srv = PreviewServerState::default();
    let info = start_or_switch_preview_server(&srv, &out_dir.to_string_lossy()).await.unwrap();
    let fp = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,width,height,codec_name",
                "-of",
                "compact",
                &info.master_url,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .unwrap();
    assert!(fp.status.success(), "ffprobe live fixture HLS failed: {}", String::from_utf8_lossy(&fp.stderr));
    let txt = String::from_utf8_lossy(&fp.stdout);
    let vc = txt.lines().filter(|l| l.contains("codec_type=video")).count();
    let ac = txt.lines().filter(|l| l.contains("codec_type=audio")).count();
    let sc = txt.lines().filter(|l| l.contains("codec_type=subtitle")).count();
    println!("LIVE FIXTURE FFPROBE: {vc} video, {ac} audio, {sc} subtitle streams");
    assert_eq!(vc, 4);
    assert_eq!(ac, 26);
    assert_eq!(sc, 27);

    if std::env::var("BUNKAI_KEEP_FIXTURE").as_deref() != Ok("1") {
        let _ = std::fs::remove_dir_all(out_dir.parent().unwrap());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_to_end_fonts_thumbnails_and_aes128_encryption() {
    let settings = AppSettings::default();
    let ffmpeg = resolve_ffmpeg(&settings);
    let font_src = PathBuf::from(r"C:\Windows\Fonts\arial.ttf");
    if !font_src.exists() {
        eprintln!("Skipping font attachment test: arial.ttf missing");
        return;
    }

    let root = std::env::temp_dir().join("bunkai_aes_font_test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let ass_path = root.join("styled.ass");
    let mkv_path = root.join("font_aes_sample.mkv");
    let out_dir = root.join("hls_out");

    std::fs::write(
        &ass_path,
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 1280\nPlayResY: 720\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,44,&H00FFFFFF,&H0000FFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,20,20,30,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.20,0:00:03.50,Default,,0,0,0,,{\\fad(200,200)\\move(640,620,640,560)}AES-128 + Font Test\n",
    )
    .unwrap();

    let synth = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=4:size=1280x720:rate=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4:sample_rate=48000",
                "-i",
                &ass_path.to_string_lossy(),
                "-attach",
                &font_src.to_string_lossy(),
                "-metadata:s:t:0",
                "mimetype=font/ttf",
                "-metadata:s:t:0",
                "filename=CustomSub.ttf",
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-map",
                "2:s:0",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-metadata:s:a:0",
                "language=eng",
                "-metadata:s:a:0",
                "title=English AAC",
                "-c:s:0",
                "ass",
                "-metadata:s:s:0",
                "language=eng",
                "-metadata:s:s:0",
                "title=Styled ASS",
                &mkv_path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("synth font/aes mkv");
    assert!(
        synth.status.success(),
        "synth font/aes mkv failed: {}",
        String::from_utf8_lossy(&synth.stderr)
    );

    let probe = run_probe_mkv(&settings, &mkv_path.to_string_lossy())
        .await
        .expect("probe font/aes mkv");
    assert_eq!(probe.attachments.len(), 1, "must detect font attachment: {:?}", probe.attachments);
    assert_eq!(probe.attachments[0].file_name, "CustomSub.ttf");
    assert_eq!(probe.attachments[0].mime_type, "font/ttf");

    let config = TranscodeConfig {
        input_path: mkv_path.to_string_lossy().to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![ResolutionTarget {
            label: "720p".into(),
            height: 720,
            bitrate_kbps: 2400,
            maxrate_kbps: 3000,
            bufsize_kbps: 4800,
        }],
        video_codec: "h264".into(),
        use_nvenc: true,
        nvenc_preset: "p4".into(),
        segment_duration: 2,
        audio_tracks: vec![AudioSelection {
            enabled: true,
            source_type: "embedded".into(),
            stream_index: Some(probe.audio_tracks[0].stream_index),
            audio_ordinal: Some(probe.audio_tracks[0].audio_ordinal),
            source_path: None,
            name: "English AAC".into(),
            language: "eng".into(),
            is_default: true,
            target_codec: "aac".into(),
            target_channels: 2,
            bitrate_kbps: 128,
        }],
        subtitle_tracks: vec![SubtitleSelection {
            enabled: true,
            source_type: "embedded".into(),
            stream_index: Some(probe.subtitle_tracks[0].stream_index),
            source_path: None,
            name: "Styled ASS".into(),
            language: "eng".into(),
            is_default: true,
            is_forced: false,
            is_ass: true,
            preserve_ass: true,
            kind: "text".into(),
        }],
        metadata_override: MetadataInput {
            title: "AES-128 & Font Test".into(),
            chapters: vec![],
            skip_intro: None,
            skip_outro: None,
        },
        clip_start_sec: None,
        clip_duration_sec: None,
        generate_thumbnails: true,
        extract_fonts: true,
        encrypt_aes128: true,
        aes128_key_url: String::new(),
        stealth_mode: false,
        generate_poster: true,
        hdr_to_sdr: false,
        normalize_audio: false,
        loudness_target_lufs: -14.0,
        dynamic_stealth_secret: false,
        logo_overlay: None,
        forensic_watermark: String::new(),
    };

    let ctrl = TranscodeController::default();
    execute_transcode_pipeline(
        &settings,
        &config,
        &ctrl,
        |_p| {},
        |l| eprintln!("{l}"),
        |fb| eprintln!("[AES FALLBACK] {fb}"),
    )
    .await
    .expect("AES-128 + font + thumbs pipeline should succeed");

    // Verify artifacts
    let enc_key_bytes = std::fs::read(out_dir.join("enc.key")).expect("enc.key exists");
    assert_eq!(enc_key_bytes.len(), 16, "AES-128 key must be 16 bytes");
    assert!(!out_dir.join(".enc.keyinfo").exists(), ".enc.keyinfo must be deleted after transcode");
    assert!(out_dir.join("fonts/CustomSub.ttf").exists(), "extracted font missing");
    assert!(out_dir.join("thumbnails/sprites.jpg").exists(), "sprites.jpg missing");
    assert!(out_dir.join("thumbnails/thumbs.vtt").exists(), "thumbs.vtt missing");

    let s0_pl = std::fs::read_to_string(out_dir.join("stream_0/playlist.m3u8")).unwrap();
    let a0_pl = std::fs::read_to_string(out_dir.join("stream_a0/playlist.m3u8")).unwrap();
    assert!(s0_pl.contains("#EXT-X-KEY:METHOD=AES-128,URI=\"../enc.key\""), "s0_pl:\n{s0_pl}");
    assert!(a0_pl.contains("#EXT-X-KEY:METHOD=AES-128,URI=\"../enc.key\""), "a0_pl:\n{a0_pl}");

    let init_bytes = std::fs::read(out_dir.join("stream_0/init.mp4")).unwrap();
    assert!(init_bytes.len() >= 8 && &init_bytes[4..8] == b"ftyp", "init.mp4 must stay unencrypted");
    let map_pos = s0_pl.find("#EXT-X-MAP:").expect("EXT-X-MAP");
    let key_pos = s0_pl.find("#EXT-X-KEY:").expect("EXT-X-KEY");
    assert!(map_pos < key_pos, "unencrypted init.mp4 must precede EXT-X-KEY:\n{s0_pl}");

    // Verify seg_000.m4s is truly AES-128-CBC encrypted on disk and decrypts back to valid fMP4
    let seg_ct = std::fs::read(out_dir.join("stream_0/seg_000.m4s")).expect("seg_000.m4s");
    assert_eq!(seg_ct.len() % 16, 0, "encrypted segment must be multiple of 16 bytes");
    assert!(
        seg_ct.len() >= 8 && &seg_ct[4..8] != b"styp" && &seg_ct[4..8] != b"moof",
        "seg_000.m4s must not contain plaintext MP4 box header"
    );
    let iv_hex = s0_pl
        .lines()
        .find_map(|l| l.split("IV=0x").nth(1))
        .expect("IV in EXT-X-KEY")
        .trim();
    let key_arr: [u8; 16] = enc_key_bytes.clone().try_into().unwrap();
    let iv_arr: [u8; 16] = hex::decode(iv_hex).unwrap().try_into().unwrap();
    let seg_pt = crate::transcode::aes128_cbc_pkcs7_decrypt(&seg_ct, &key_arr, &iv_arr)
        .expect("decrypt seg_000.m4s");
    assert!(
        seg_pt.len() >= 8 && (&seg_pt[4..8] == b"styp" || &seg_pt[4..8] == b"moof"),
        "decrypted seg_000.m4s must start with fMP4 styp/moof box, got {:?}",
        &seg_pt[4..8.min(seg_pt.len())]
    );

    let meta_str = std::fs::read_to_string(out_dir.join("metadata.json")).unwrap();
    assert!(meta_str.contains("\"thumbnails_vtt\": \"thumbnails/thumbs.vtt\""), "meta:\n{meta_str}");
    assert!(meta_str.contains("\"encrypted_aes128\": true"), "meta:\n{meta_str}");
    assert!(meta_str.contains("\"uri\": \"fonts/CustomSub.ttf\""), "meta:\n{meta_str}");

    // Verify preview server MIME types
    let srv = PreviewServerState::default();
    let info = start_or_switch_preview_server(&srv, &out_dir.to_string_lossy()).await.unwrap();
    let (st1, h1, _) = raw_http_get(info.port, "/hls/thumbnails/sprites.jpg", None).await;
    assert!(st1.contains("200") && h1.contains("image/jpeg"), "sprites mime: {st1} {h1}");
    let (st2, h2, _) = raw_http_get(info.port, "/hls/fonts/CustomSub.ttf", None).await;
    assert!(st2.contains("200") && h2.contains("font/ttf"), "font mime: {st2} {h2}");
    let (st3, h3, b3) = raw_http_get(info.port, "/hls/enc.key", None).await;
    assert!(st3.contains("200") && h3.contains("application/octet-stream") && b3.len() == 16, "key mime: {st3} {h3}");

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_to_end_stealth_anti_idm_mode_zero_media_extensions() {
    let settings = AppSettings::default();
    let ffmpeg = resolve_ffmpeg(&settings);
    let ffprobe = resolve_ffprobe(&settings);

    let root = std::env::temp_dir().join("bunkai_stealth_e2e");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mkv_path = root.join("stealth_src.mkv");
    let out_dir = root.join("hls_out");

    let synth = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y", "-v", "error",
                "-f", "lavfi", "-i", "testsrc2=duration=4:size=1280x720:rate=24",
                "-f", "lavfi", "-i", "sine=frequency=440:duration=4:sample_rate=48000",
                "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "128k",
                "-metadata:s:a:0", "language=eng",
                &mkv_path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .unwrap();
    assert!(synth.status.success());

    let probe = run_probe_mkv(&settings, &mkv_path.to_string_lossy()).await.unwrap();
    let config = TranscodeConfig {
        input_path: mkv_path.to_string_lossy().to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![ResolutionTarget {
            label: "720p".into(), height: 720, bitrate_kbps: 2400, maxrate_kbps: 3000, bufsize_kbps: 4800,
        }],
        video_codec: "h264".into(),
        use_nvenc: true,
        nvenc_preset: "p4".into(),
        segment_duration: 2,
        audio_tracks: vec![AudioSelection {
            enabled: true, source_type: "embedded".into(),
            stream_index: Some(probe.audio_tracks[0].stream_index),
            audio_ordinal: Some(probe.audio_tracks[0].audio_ordinal),
            source_path: None, name: "English".into(), language: "eng".into(),
            is_default: true, target_codec: "aac".into(), target_channels: 2, bitrate_kbps: 128,
        }],
        subtitle_tracks: vec![],
        metadata_override: MetadataInput {
            title: "Stealth Shield Test".into(), chapters: vec![], skip_intro: None, skip_outro: None,
        },
        clip_start_sec: None,
        clip_duration_sec: None,
        generate_thumbnails: true,
        extract_fonts: false,
        encrypt_aes128: true,
        aes128_key_url: String::new(),
        stealth_mode: true,
        generate_poster: true,
        hdr_to_sdr: false,
        normalize_audio: false,
        loudness_target_lufs: -14.0,
        dynamic_stealth_secret: false,
        logo_overlay: None,
        forensic_watermark: String::new(),
    };

    let ctrl = TranscodeController::default();
    execute_transcode_pipeline(&settings, &config, &ctrl, |_p| {}, |l| eprintln!("{l}"), |_| {})
        .await
        .expect("stealth pipeline should succeed");

    // 1. Assert ZERO media extensions remain anywhere in out_dir
    fn check_no_media_ext(dir: &std::path::Path) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                check_no_media_ext(&p);
            } else {
                let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                assert!(
                    !matches!(ext.as_str(), "m3u8" | "mp4" | "m4s" | "ts" | "key"),
                    "Forbidden media extension leaked in stealth output: {}",
                    p.display()
                );
            }
        }
    }
    check_no_media_ext(&out_dir);

    // 2. Assert BNKM1 manifest, BNKK1 key.bin, BNKS1 hdr.bin & chk_*.bin
    let wire = std::fs::read_to_string(out_dir.join("manifest.bin")).unwrap();
    assert!(wire.starts_with("BNKM1.") && !wire.contains("#EXTM3U"));
    let dec_master = crate::stealth::decrypt_manifest_bnkm1(&wire).unwrap();
    assert!(dec_master.contains("stream_0/index.bin"));
    assert!(dec_master.contains("stream_a0/index.bin"));

    let key_bin = std::fs::read(out_dir.join("key.bin")).unwrap();
    assert_eq!(key_bin.len(), 48);
    assert_eq!(&key_bin[..5], b"BNKK1");
    let _cek = crate::stealth::unwrap_key_bnkk1(&key_bin).unwrap();

    let hdr_bin = std::fs::read(out_dir.join("stream_0/hdr.bin")).unwrap();
    assert_eq!(&hdr_bin[..5], b"BNKS1");
    let hdr_plain = crate::stealth::unscramble_segment_bnks1(&hdr_bin).unwrap();
    assert_eq!(&hdr_plain[4..8], b"ftyp");

    // 3. Assert ffprobe fails on stealth manifest.bin via preview server
    let srv = PreviewServerState::default();
    let info = start_or_switch_preview_server(&srv, &out_dir.to_string_lossy()).await.unwrap();
    assert!(info.master_url.ends_with("/hls/manifest.bin"));
    let (st, hdrs, _) = raw_http_get(info.port, "/hls/manifest.bin", None).await;
    assert!(st.contains("200") && hdrs.contains("application/octet-stream"));
    let fp = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args(["-v", "error", &info.master_url])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .unwrap();
    assert!(!fp.status.success(), "ffprobe must NOT be able to parse stealth manifest.bin!");

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn generate_full_episode_stealth_demo() {
    let mkv_env = std::env::var("BUNKAI_E2E_FIXTURE_MKV")
        .expect("set BUNKAI_E2E_FIXTURE_MKV to a local 4K multi-track MKV path");
    let mkv_str = mkv_env.as_str();
    let out_dir = std::env::temp_dir().join("bunkai_full_ep_stealth").join("hls_out");
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).unwrap();

    let settings = AppSettings::default();
    let probe = run_probe_mkv(&settings, mkv_str).await.expect("probe full ep");

    // Pick Thai, Japanese, English audio dubs
    let wanted_langs = ["tha", "jpn", "eng"];
    let mut selected_audios = Vec::new();
    for lang in wanted_langs {
        if let Some(a) = probe.audio_tracks.iter().find(|t| t.language.eq_ignore_ascii_case(lang)) {
            selected_audios.push(AudioSelection {
                enabled: true,
                source_type: "embedded".into(),
                stream_index: Some(a.stream_index),
                audio_ordinal: Some(a.audio_ordinal),
                source_path: None,
                name: a.title.clone(),
                language: a.language.clone(),
                is_default: lang == "tha",
                target_codec: "copy".into(),
                target_channels: a.channels,
                bitrate_kbps: 192,
            });
        }
    }
    if selected_audios.is_empty() {
        for (i, a) in probe.audio_tracks.iter().take(3).enumerate() {
            selected_audios.push(AudioSelection {
                enabled: true,
                source_type: "embedded".into(),
                stream_index: Some(a.stream_index),
                audio_ordinal: Some(a.audio_ordinal),
                source_path: None,
                name: a.title.clone(),
                language: a.language.clone(),
                is_default: i == 0,
                target_codec: "copy".into(),
                target_channels: a.channels,
                bitrate_kbps: 192,
            });
        }
    }

    let config = TranscodeConfig {
        input_path: mkv_str.to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![
            ResolutionTarget { label: "4K 2160p".into(), height: 2160, bitrate_kbps: 12000, maxrate_kbps: 15000, bufsize_kbps: 24000 },
            ResolutionTarget { label: "1080p".into(), height: 1080, bitrate_kbps: 4500, maxrate_kbps: 5600, bufsize_kbps: 9000 },
            ResolutionTarget { label: "720p".into(), height: 720, bitrate_kbps: 2500, maxrate_kbps: 3100, bufsize_kbps: 5000 },
            ResolutionTarget { label: "480p".into(), height: 480, bitrate_kbps: 1200, maxrate_kbps: 1500, bufsize_kbps: 2400 },
        ],
        video_codec: "h264".into(),
        use_nvenc: true,
        nvenc_preset: "p4".into(),
        segment_duration: 6,
        audio_tracks: selected_audios,
        subtitle_tracks: probe
            .subtitle_tracks
            .iter()
            .map(|s| SubtitleSelection {
                enabled: s.kind == "text",
                source_type: "embedded".into(),
                stream_index: Some(s.stream_index),
                source_path: None,
                name: s.title.clone(),
                language: s.language.clone(),
                is_default: s.is_default,
                is_forced: s.is_forced,
                is_ass: s.is_ass,
                preserve_ass: true,
                kind: s.kind.clone(),
            })
            .collect(),
        metadata_override: MetadataInput {
            title: probe.title.clone(),
            chapters: probe.chapters.clone(),
            skip_intro: probe.skip_intro.clone(),
            skip_outro: probe.skip_outro.clone(),
        },
        clip_start_sec: None,
        clip_duration_sec: None,
        generate_thumbnails: true,
        extract_fonts: true,
        encrypt_aes128: true,
        aes128_key_url: String::new(),
        stealth_mode: true,
        generate_poster: true,
        hdr_to_sdr: false,
        normalize_audio: false,
        loudness_target_lufs: -14.0,
        dynamic_stealth_secret: false,
        logo_overlay: None,
        forensic_watermark: String::new(),
    };

    let t0 = std::time::Instant::now();
    let ctrl = TranscodeController::default();
    let summary = execute_transcode_pipeline(
        &settings,
        &config,
        &ctrl,
        |_p| {},
        |l| {
            if l.starts_with('[') && !l.starts_with("[cmd]") {
                eprintln!("{l}");
            }
        },
        |fb| eprintln!("[FALLBACK] {fb}"),
    )
    .await
    .expect("full episode stealth transcode");
    println!(
        "FULL_EP_STEALTH_DONE in {:.1}s | out={} | encoder={} | {}V {}A {}S",
        t0.elapsed().as_secs_f64(),
        summary.output_dir,
        summary.encoder_used,
        summary.video_count,
        summary.audio_count,
        summary.subtitle_count
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_to_end_av1_logo_loudnorm_dynamic_vault_v2() {
    use crate::transcode::LogoOverlayConfig;

    let settings = AppSettings::default();
    let ffmpeg = resolve_ffmpeg(&settings);
    let root = std::env::temp_dir().join("bunkai_av1_v2_test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mkv_path = root.join("src.mkv");
    let out_dir = root.join("hls_out");
    let logo_svg = root.join("brand.svg");
    std::fs::write(
        &logo_svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40"><rect width="120" height="40" rx="8" fill="#06b6d4"/><text x="60" y="26" font-family="sans-serif" font-weight="700" font-size="18" text-anchor="middle" fill="#041016">BUNKAI</text></svg>"##,
    )
    .unwrap();

    let st = no_window_tokio(
        tokio::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=4:size=1280x720:rate=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4:sample_rate=48000",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-metadata:s:a:0",
                "language=tha",
                &mkv_path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .expect("synth mkv");
    assert!(st.status.success());

    let probe = run_probe_mkv(&settings, &mkv_path.to_string_lossy()).await.unwrap();
    let cfg = TranscodeConfig {
        input_path: mkv_path.to_string_lossy().to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![ResolutionTarget {
            label: "720p".to_string(),
            height: 720,
            bitrate_kbps: 1500,
            maxrate_kbps: 2000,
            bufsize_kbps: 3000,
        }],
        video_codec: "av1".to_string(),
        use_nvenc: true,
        nvenc_preset: "p4".to_string(),
        segment_duration: 2,
        audio_tracks: vec![AudioSelection {
            enabled: true,
            source_type: "embedded".to_string(),
            stream_index: Some(probe.audio_tracks[0].stream_index),
            audio_ordinal: Some(0),
            source_path: None,
            name: "Thai".to_string(),
            language: "tha".to_string(),
            is_default: true,
            target_codec: "aac".to_string(),
            target_channels: 2,
            bitrate_kbps: 128,
        }],
        subtitle_tracks: vec![],
        metadata_override: MetadataInput {
            title: "AV1 Stealth V2 Test".to_string(),
            chapters: vec![],
            skip_intro: None,
            skip_outro: None,
        },
        clip_start_sec: None,
        clip_duration_sec: None,
        generate_thumbnails: true,
        generate_poster: true,
        extract_fonts: false,
        hdr_to_sdr: false,
        normalize_audio: true,
        loudness_target_lufs: -14.0,
        encrypt_aes128: true,
        aes128_key_url: String::new(),
        stealth_mode: true,
        dynamic_stealth_secret: true,
        logo_overlay: Some(LogoOverlayConfig {
            enabled: true,
            source_path: logo_svg.to_string_lossy().to_string(),
            position: "bottom-right".to_string(),
            opacity: 0.85,
            size_px: 56,
            href: String::new(),
        }),
        forensic_watermark: "UID-TEST".to_string(),
    };

    let ctrl = TranscodeController::default();
    let summary = execute_transcode_pipeline(
        &settings,
        &cfg,
        &ctrl,
        |_p| {},
        |l| eprintln!("{l}"),
        |fb| eprintln!("[FALLBACK] {fb}"),
    )
    .await
    .expect("av1 stealth v2 transcode");
    println!("AV1_V2_ENCODER: {}", summary.encoder_used);

    assert!(out_dir.join("manifest.bin").exists());
    assert!(out_dir.join("key.bin").exists());
    assert!(out_dir.join("vault.bin").exists());
    assert!(out_dir.join("poster.webp").exists());
    assert!(out_dir.join("logo.svg").exists());

    let vault = std::fs::read(out_dir.join("vault.bin")).unwrap();
    let ep_secret = crate::stealth::unseal_episode_vault(&vault, &settings.gateway_master_secret)
        .expect("unseal vault");
    let manifest_wire = std::fs::read_to_string(out_dir.join("manifest.bin")).unwrap();
    assert!(manifest_wire.starts_with("BNKM2."));
    let manifest_plain = crate::stealth::decrypt_manifest_bnkm2(&manifest_wire, &ep_secret)
        .expect("decrypt bnkm2");
    assert!(manifest_plain.contains("av01."));

    let meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out_dir.join("metadata.json")).unwrap())
            .unwrap();
    assert_eq!(meta["dynamic_stealth_v2"], true);
    assert_eq!(meta["poster"], "poster.webp");
    assert_eq!(meta["logo_overlay"]["uri"], "logo.svg");
    assert_eq!(meta["logo_overlay"]["position"], "bottom-right");
    assert_eq!(meta["forensic_watermark"], "UID-TEST");

    // Ensure zero leaked media extensions
    fn check_no_media(dir: &std::path::Path) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                check_no_media(&p);
            } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
                assert!(
                    !matches!(ext.to_ascii_lowercase().as_str(), "m3u8" | "mp4" | "m4s" | "ts" | "key"),
                    "Leaked media extension: {}",
                    p.display()
                );
            }
        }
    }
    check_no_media(&out_dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn generate_s01e12_av1_stealthv2_demo() {
    use crate::transcode::LogoOverlayConfig;

    let src_env = std::env::var("BUNKAI_E2E_FIXTURE_MKV")
        .expect("set BUNKAI_E2E_FIXTURE_MKV to a local 4K multi-track MKV path");
    let src = src_env.as_str();
    let settings = AppSettings::default();
    let probe = run_probe_mkv(&settings, src).await.expect("probe S01E12");
    let out_dir = std::env::temp_dir().join("bunkai_s01e12_av1_v2");
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).unwrap();

    let logo_svg = out_dir.parent().unwrap().join("bunkai_brand_logo.svg");
    std::fs::write(
        &logo_svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 180 48"><rect width="180" height="48" rx="10" fill="rgba(10,14,22,0.82)" stroke="rgba(6,182,212,0.75)" stroke-width="2"/><rect x="10" y="10" width="28" height="28" rx="7" fill="#06b6d4"/><text x="24" y="30" font-family="Inter,Arial,sans-serif" font-weight="800" font-size="18" text-anchor="middle" fill="#061018">B</text><text x="48" y="31" font-family="Inter,Arial,sans-serif" font-weight="700" font-size="19" fill="#ffffff">Bunkai<tspan fill="#22d3ee">HLS</tspan></text></svg>"##,
    )
    .unwrap();

    let mut picked_audio = Vec::new();
    for lang in ["tha", "jpn", "eng"] {
        if let Some(a) = probe.audio_tracks.iter().find(|t| t.language.to_lowercase().starts_with(&lang[..2])) {
            picked_audio.push(AudioSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(a.stream_index),
                audio_ordinal: Some(a.audio_ordinal),
                source_path: None,
                name: a.title.clone(),
                language: a.language.clone(),
                is_default: picked_audio.is_empty(),
                target_codec: "aac".to_string(),
                target_channels: 2,
                bitrate_kbps: 192,
            });
        }
    }
    if picked_audio.is_empty() && !probe.audio_tracks.is_empty() {
        let a = &probe.audio_tracks[0];
        picked_audio.push(AudioSelection {
            enabled: true,
            source_type: "embedded".to_string(),
            stream_index: Some(a.stream_index),
            audio_ordinal: Some(a.audio_ordinal),
            source_path: None,
            name: a.title.clone(),
            language: a.language.clone(),
            is_default: true,
            target_codec: "aac".to_string(),
            target_channels: 2,
            bitrate_kbps: 192,
        });
    }

    let picked_subs: Vec<SubtitleSelection> = probe
        .subtitle_tracks
        .iter()
        .filter(|s| matches!(s.language.to_lowercase().as_str(), "tha" | "eng" | "jpn") && s.kind == "text")
        .take(3)
        .enumerate()
        .map(|(i, s)| SubtitleSelection {
            enabled: true,
            source_type: "embedded".to_string(),
            stream_index: Some(s.stream_index),
            source_path: None,
            name: s.title.clone(),
            language: s.language.clone(),
            is_default: i == 0,
            is_forced: s.is_forced,
            is_ass: s.is_ass,
            preserve_ass: true,
            kind: s.kind.clone(),
        })
        .collect();

    let cfg = TranscodeConfig {
        input_path: src.to_string(),
        output_dir: out_dir.to_string_lossy().to_string(),
        resolutions: vec![
            ResolutionTarget { label: "1080p".to_string(), height: 1080, bitrate_kbps: 3000, maxrate_kbps: 4000, bufsize_kbps: 6000 },
            ResolutionTarget { label: "720p".to_string(), height: 720, bitrate_kbps: 1600, maxrate_kbps: 2200, bufsize_kbps: 3200 },
        ],
        video_codec: "av1".to_string(),
        use_nvenc: true,
        nvenc_preset: "p4".to_string(),
        segment_duration: 4,
        audio_tracks: picked_audio,
        subtitle_tracks: picked_subs,
        metadata_override: MetadataInput {
            title: format!("{} [AV1 · Loudnorm -14 · Stealth v2]", probe.title),
            chapters: probe.chapters.clone(),
            skip_intro: probe.skip_intro.clone(),
            skip_outro: probe.skip_outro.clone(),
        },
        clip_start_sec: Some(60.0),
        clip_duration_sec: Some(60.0),
        generate_thumbnails: true,
        generate_poster: true,
        extract_fonts: true,
        hdr_to_sdr: false,
        normalize_audio: true,
        loudness_target_lufs: -14.0,
        encrypt_aes128: true,
        aes128_key_url: String::new(),
        stealth_mode: true,
        dynamic_stealth_secret: true,
        logo_overlay: Some(LogoOverlayConfig {
            enabled: true,
            source_path: logo_svg.to_string_lossy().to_string(),
            position: "top-right".to_string(),
            opacity: 0.9,
            size_px: 44,
            href: String::new(),
        }),
        forensic_watermark: String::new(),
    };

    let t0 = std::time::Instant::now();
    let ctrl = TranscodeController::default();
    let summary = execute_transcode_pipeline(
        &settings,
        &cfg,
        &ctrl,
        |_p| {},
        |l| if l.starts_with('[') && !l.starts_with("[cmd]") { eprintln!("{l}"); },
        |fb| eprintln!("[FALLBACK] {fb}"),
    )
    .await
    .expect("S01E12 AV1 Stealth v2 demo");
    println!(
        "S01E12_AV1_V2_DONE in {:.1}s | out={} | encoder={} | {}V {}A {}S",
        t0.elapsed().as_secs_f64(),
        summary.output_dir,
        summary.encoder_used,
        summary.video_count,
        summary.audio_count,
        summary.subtitle_count
    );
}
