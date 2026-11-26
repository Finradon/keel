use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/golden");

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_keel-metrics"))
        .args(args)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

fn project(files: &[(&str, &[u8])]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (rel, content) in files {
        let path = dir.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    dir
}

fn path_str(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn golden() {
    let out = run(&[GOLDEN]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "{\"version\":\"0.2.0\",\"loc\":37,\"max_cc\":11,\"high_cc_fns\":1,\"erosion\":0.649,\"verbosity\":0.027,\"clone_ratio\":0.0,\"lint_ratio\":0.027,\"callables\":5,\"test_loc\":7}\n"
    );
}

#[test]
fn test_loc_counts_test_code_only() {
    let dir = project(&[
        (
            "src/lib.rs",
            b"pub fn a() {}\n#[cfg(test)]\nmod t {\n    #[test]\n    fn b() {}\n}\n",
        ),
        ("tests/e2e.rs", b"#[test]\nfn e() {}\n"),
        ("tests/fixtures/bad.rs", b"fn a( {"),
        ("examples/x.rs", b"fn main() {}\n"),
    ]);
    let out = run(&[path_str(dir.path())]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        (v["loc"].as_u64(), v["test_loc"].as_u64()),
        (Some(1), Some(7))
    );
}

#[test]
fn no_high_cc_erosion_is_positive_zero() {
    let dir = project(&[("src/lib.rs", b"pub fn a() {}\n")]);
    let text = stdout(&run(&[path_str(dir.path())]));
    assert!(text.contains("\"erosion\":0.0,"), "{text}");
}

#[test]
fn deterministic() {
    assert_eq!(run(&[GOLDEN]).stdout, run(&[GOLDEN]).stdout);
}

#[test]
fn empty_dir_all_zero() {
    let dir = TempDir::new().unwrap();
    let out = run(&[path_str(dir.path())]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stdout(&out),
        "{\"version\":\"0.2.0\",\"loc\":0,\"max_cc\":0,\"high_cc_fns\":0,\"erosion\":0.0,\"verbosity\":0.0,\"clone_ratio\":0.0,\"lint_ratio\":0.0,\"callables\":0,\"test_loc\":0}\n"
    );
}

#[test]
fn missing_dir_exit_1() {
    let dir = TempDir::new().unwrap();
    let out = run(&[path_str(&dir.path().join("nope"))]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
}

#[test]
fn file_as_dir_exit_1() {
    let dir = project(&[("a.rs", b"fn a() {}")]);
    let out = run(&[path_str(&dir.path().join("a.rs"))]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
}

#[test]
fn parse_error_exit_2() {
    let dir = project(&[("src/lib.rs", b"fn a( {")]);
    let out = run(&[path_str(dir.path())]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("src/lib.rs:1:"), "{}", stderr(&out));
}

#[test]
fn non_utf8_exit_2() {
    let dir = project(&[("src/bad.rs", &[0xff, 0xfe])]);
    let out = run(&[path_str(dir.path())]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("src/bad.rs"), "{}", stderr(&out));
}

#[test]
fn bad_config_exit_1() {
    let dir = project(&[
        ("src/lib.rs", b"fn a() {}"),
        ("keel-metrics.toml", b"[paths]\nnope = 1\n"),
    ]);
    let out = run(&[path_str(dir.path())]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
}

#[test]
fn local_rules_add_key() {
    let src: &[u8] = b"pub fn a() {\n    todo!()\n}\n";
    let rule: &[u8] = b"id: no-todo\nlanguage: rust\nrule:\n  pattern: todo!()\n";
    let plain = project(&[("src/lib.rs", src)]);
    let with_rules = project(&[
        ("src/lib.rs", src),
        (".keel-rules/todo.yml", rule),
        ("keel-metrics.toml", b"[rules]\nlocal = \".keel-rules\"\n"),
    ]);
    let parse = |dir: &TempDir| -> serde_json::Value {
        serde_json::from_str(&stdout(&run(&[path_str(dir.path())]))).unwrap()
    };
    let (a, b) = (parse(&plain), parse(&with_rules));
    assert!(a.get("verbosity_local").is_none());
    assert_eq!(b["verbosity_local"], 0.3333);
    assert_eq!(a["verbosity"], b["verbosity"]);
    let text = stdout(&run(&[path_str(with_rules.path())]));
    assert!(
        text.trim_end().ends_with("\"verbosity_local\":0.3333}"),
        "{text}"
    );
}

#[test]
fn detail_sections() {
    let out = run(&[GOLDEN, "--detail"]);
    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    for needle in ["grade", "util.rs:11", "allow-lint", "util.rs:1"] {
        assert!(text.contains(needle), "missing {needle}: {text}");
    }
}

#[test]
fn version_flag() {
    assert_eq!(stdout(&run(&["--version"])), "keel-metrics 0.2.0\n");
}

#[test]
fn bad_usage_exit_1() {
    assert_eq!(run(&[]).status.code(), Some(1));
    assert_eq!(run(&["a", "b", "c"]).status.code(), Some(1));
}
