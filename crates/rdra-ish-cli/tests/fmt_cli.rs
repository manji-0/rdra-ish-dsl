//! `fmt --write` rewrites the file in place, so it must keep every comment.

use std::path::Path;
use std::process::Command;

#[test]
fn fmt_write_keeps_comments() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt_cli_comments");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.rdra");
    std::fs::write(
        &path,
        "module a\n\n// sources/a.txt:12\nactor A \"a\" // trailing\n/* footer */\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("fmt")
        .arg("--write")
        .arg(&path)
        .output()
        .expect("rdra-ish runs");

    assert!(output.status.success());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "module a\n\n// sources/a.txt:12\nactor A \"a\" // trailing\n\n/* footer */\n"
    );
}

/// A write that fails partway, as on a full disk, leaves the file as it was and nothing
/// beside it. A limit on the size of a file stands in for the disk.
#[cfg(unix)]
#[test]
fn fmt_write_that_fails_leaves_the_file_whole() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt_cli_full_disk");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.rdra");
    let source = format!("module a\n{}", "actor   A \"a\"\n".repeat(500));
    std::fs::write(&path, &source).unwrap();

    let output = Command::new("sh")
        .args([
            "-c",
            "trap '' XFSZ; ulimit -f 1; exec \"$0\" fmt --write \"$1\"",
        ])
        .arg(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg(&path)
        .output()
        .expect("sh runs");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("failed to write"), "{stderr}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
}

/// Through a link the file it names is formatted, and keeps its mode; the link stays.
#[cfg(unix)]
#[test]
fn fmt_write_keeps_a_link_and_the_mode() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt_cli_link");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (real, link) = (dir.join("real.rdra"), dir.join("link.rdra"));
    let source = "module a\nactor   A \"a\"\n";
    std::fs::write(&real, source).unwrap();
    symlink("real.rdra", &link).unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["fmt", "--write"])
        .arg(&link)
        .output()
        .expect("rdra-ish runs");

    assert!(output.status.success());
    let text = std::fs::read_to_string(&real).unwrap();
    assert_eq!(text, "module a\n\nactor A \"a\"\n");
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    let mode = std::fs::metadata(&real).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}
