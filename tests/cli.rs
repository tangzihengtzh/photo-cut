use image::{Rgba, RgbaImage};
use photo_cut::library::sidecar;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use tempfile::tempdir;

fn fixture(dir: &Path, name: &str, w: u32, h: u32) {
    RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, 60, 255]))
        .save(dir.join(name))
        .unwrap();
}

fn run(dir: &Path, args: &[&str], stdin: Option<Value>, code: i32) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_photo-cut-cli"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(data) = stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["ok"], code == 0);
    report["data"].clone()
}

#[test]
fn persistent_marks_and_reimport_do_not_mutate_the_photo() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fixture(root, "旅途 01.png", 100, 60);
    fixture(root, "旅途 01.bmp", 80, 40);
    let source = root.join("旅途 01.png");
    let initial = fs::read(&source).unwrap();
    let part = run(
        root,
        &[
            "mark",
            "旅途 01.png",
            "--points",
            "4,5 4,54",
            "--starred",
            "true",
        ],
        None,
        0,
    );
    assert!(sidecar(&source).exists());
    assert!(!sidecar(&root.join("旅途 01.bmp")).exists());
    let inspected = run(root, &["inspect", "旅途 01.png"], None, 0);
    assert_eq!(inspected["recipe"], part["recipe"]);
    assert!(inspected["output_size"].is_null());
    let batch = run(root, &["export", "旅途 01.png"], None, 0);
    assert_eq!(batch["skips"][0]["reason"], "partial");
    run(
        root,
        &["mark", "旅途 01.png", "--points", "4,5 4,54 93,54 93,5"],
        None,
        0,
    );
    let f = run(
        root,
        &["preview", "旅途 01.png", "-o", "out/test.png"],
        None,
        0,
    );
    assert_eq!(f["full_size"], json!([90, 50]));
    let img = image::open(root.join("out/test.png")).unwrap().to_rgba8();
    assert_eq!(img.get_pixel(89, 49).0, [93, 54, 60, 255]);
    run(
        root,
        &["preview", "旅途 01.png", "-o", "out/test.png"],
        None,
        1,
    );
    let cleared = run(root, &["clear", "旅途 01.png"], None, 0);
    assert_eq!(cleared["recipe"]["starred"], true);
    assert_eq!(cleared["recipe"]["points"], json!([]));
    assert_eq!(fs::read(&source).unwrap(), initial);
}

#[test]
fn scan_sync_dry_run_scaling_and_preservation() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("more")).unwrap();
    fixture(root, "sample.png", 11, 21);
    fixture(root, "more/b.png", 101, 61);
    fs::write(root.join("notes.txt"), "ignored").unwrap();
    assert_eq!(run(root, &["scan", "."], None, 0)["succeeded"], 1);
    assert_eq!(
        run(
            root,
            &["scan", ".", "sample.png", "-r", "--verify"],
            None,
            0
        )["succeeded"],
        2
    );
    run(
        root,
        &[
            "mark",
            "sample.png",
            "--normalized",
            "--points",
            "0.1,0.2 0.1,1 1,1 1,0.2",
        ],
        None,
        0,
    );
    run(root, &["mark", "more/b.png", "--starred", "true"], None, 0);
    let dest = sidecar(&root.join("more/b.png"));
    let old = fs::read(&dest).unwrap();
    run(
        root,
        &["sync", "sample.png", ".", "-r", "--dry-run"],
        None,
        0,
    );
    assert_eq!(old, fs::read(&dest).unwrap());
    let report = run(root, &["sync", "sample.png", ".", "-r"], None, 0);
    assert_eq!(report["succeeded"], 1);
    let recipe = &report["results"][0]["recipe"];
    assert_eq!(recipe["points"][0], json!({"x":10.0,"y":12.0}));
    assert_eq!(recipe["starred"], true);
    assert_eq!(
        run(root, &["sync", "sample.png", "more/b.png"], None, 0)["skipped"],
        1
    );
    let plan = run(
        root,
        &[
            "export",
            ".",
            "-r",
            "--only-starred",
            "--dry-run",
            "-o",
            "dest",
        ],
        None,
        0,
    );
    assert_eq!(plan["succeeded"], 1);
    assert!(!root.join("dest").exists());
}

#[test]
fn every_encoder_roundtrips_and_never_clobbers() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fixture(root, "source.png", 52, 40);
    run(
        root,
        &["mark", "source.png", "--points", "0,0 0,37 47,37 47,0"],
        None,
        0,
    );
    for format in ["jpg", "png", "tiff", "bmp", "gif", "webp", "tga", "qoi"] {
        let report = run(
            root,
            &[
                "export",
                "source.png",
                "-o",
                "out",
                "-f",
                format,
                "--start",
                "17",
            ],
            None,
            0,
        );
        let out = root.join(format!("out/17.{format}"));
        assert_eq!(
            Path::new(report["results"][0]["output"].as_str().unwrap()),
            out
        );
        let back = run(root, &["inspect", out.to_str().unwrap()], None, 0);
        assert_eq!(back["output_size"], json!([48, 38]));
    }
    run(
        root,
        &[
            "export",
            "source.png",
            "-o",
            "out",
            "-f",
            "png",
            "--start",
            "17",
        ],
        None,
        0,
    );
    assert!(root.join("out/17 (1).png").is_file());
}

#[test]
fn conflict_and_bad_input_fail_closed() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fixture(root, "a.bmp", 10, 10);
    run(
        root,
        &["mark", "a.bmp", "--points", "1,1 3,3 1,3 3,1"],
        None,
        1,
    );
    run(
        root,
        &[
            "mark",
            "a.bmp",
            "--points",
            "1,1",
            "--expect-crc32",
            "00000000",
        ],
        None,
        1,
    );
    let path = root.join("a.bmp");
    let file = sidecar(&path);
    assert!(!file.exists());
    run(root, &["mark", "a.bmp", "--points", "2,3"], None, 0);
    let old = fs::read(&file).unwrap();
    RgbaImage::new(10, 10).save(&path).unwrap();
    run(root, &["clear", "a.bmp"], None, 1);
    assert_eq!(old, fs::read(&file).unwrap());
    fs::write(&file, "invalid").unwrap();
    run(root, &["mark", "a.bmp", "--points", "2,3"], None, 1);
    assert_eq!(fs::read(&file).unwrap(), b"invalid");
    run(root, &["export", "a.bmp", "-f", "bogus"], None, 2);
}

#[test]
fn mixed_batch_stdin_reports_successes_and_failures() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fixture(root, "ok.png", 10, 10);
    fs::write(root.join("bad.jpg"), "not a photo").unwrap();
    let batch = run(
        root,
        &["apply"],
        Some(json!([
            {"path":"ok.png","points":[{"x":0,"y":0},{"x":0,"y":9},{"x":9,"y":9},{"x":9,"y":0}]},
            {"path":"bad.jpg","starred":true}
        ])),
        3,
    );
    assert_eq!(batch["succeeded"], 1);
    assert_eq!(batch["failed"], 1);
    let export = run(root, &["export", "."], None, 3);
    assert_eq!(export["succeeded"], 1);
    assert_eq!(export["failed"], 1);
    assert!(root.join("ok_cut.jpg").exists());
}

#[test]
fn camera_orientation_is_applied_before_marking() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&image::RgbImage::new(12, 32))
        .unwrap();
    // EXIF IFD0 orientation = 6, rotate 90 degrees clockwise.
    let metadata = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let mut exif = vec![255, 225];
    exif.extend_from_slice(&((metadata.len() + 2) as u16).to_be_bytes());
    exif.extend_from_slice(metadata);
    jpeg.splice(2..2, exif);
    fs::write(root.join("camera.jpg"), jpeg).unwrap();
    let report = run(root, &["inspect", "camera.jpg"], None, 0);
    assert_eq!(report["output_size"], json!([32, 12]));
}
