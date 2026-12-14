//! End-to-end tests of the `eidorythm` binary.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use eidorythm_scene::{
    json_schema, json_schema_string, load_and_validate, load_str, to_canonical_string,
};
use eidorythm_sdk::{edit_json_schema, edit_json_schema_string};
use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_eidorythm");

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects")
}

fn fixture(name: &str) -> String {
    fixtures().join(name).display().to_string()
}

/// A fresh, empty directory for one test's files.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("eidorythm-cli")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

/// Runs the binary with `args`.
///
/// A `frame` or `render` run must ask for the CPU backend, so the default
/// tests never open a GPU device even in a build with the `gpu` feature.
fn run(args: &[&str]) -> Output {
    assert_cpu_backend(args);
    Command::new(BIN).args(args).output().unwrap()
}

/// Runs the binary with `args` and the child's `PATH` set to `path`, under
/// the same CPU-only rule as [`run`].
fn run_with_path(args: &[&str], path: &OsStr) -> Output {
    assert_cpu_backend(args);
    Command::new(BIN)
        .args(args)
        .env("PATH", path)
        .output()
        .unwrap()
}

/// Asserts that a `frame` or `render` run passes `--backend cpu`, and, in a
/// build with the `gpu` feature, that a `benchmark` run does not ask for its
/// GPU sample.
fn assert_cpu_backend(args: &[&str]) {
    if matches!(args.first(), Some(&("frame" | "render"))) {
        assert!(
            args.windows(2).any(|pair| pair == ["--backend", "cpu"]),
            "a default test must render with --backend cpu: {args:?}"
        );
    }
    if cfg!(feature = "gpu") && args.first() == Some(&"benchmark") {
        assert!(
            !args.windows(2).any(|pair| pair == ["--backend", "gpu"])
                && !args.contains(&"--backend=gpu"),
            "a default test must not benchmark the GPU: {args:?}"
        );
    }
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).unwrap()
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

/// Parses stdout as exactly one JSON document.
fn json_stdout(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|err| panic!("stdout is not one JSON document ({err}): {output:?}"))
}

/// Asserts a failure printed `{"errors": [..]}` (with `"valid": false` when
/// `valid_key`) and returns the errors.
fn json_errors(output: &Output, valid_key: bool) -> Vec<Value> {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        stderr(output),
        "",
        "--json failures print nothing on stderr"
    );
    let document = json_stdout(output);
    let object = document.as_object().unwrap();
    assert_eq!(
        object.get("valid"),
        valid_key.then_some(&Value::Bool(false))
    );
    assert_eq!(object.len(), if valid_key { 2 } else { 1 }, "{document}");
    let errors = object["errors"].as_array().unwrap().clone();
    assert!(!errors.is_empty());
    for error in &errors {
        assert!(error["code"].is_string(), "{error}");
        assert!(error["path"].is_string(), "{error}");
        assert!(
            error["node_id"].is_string() || error["node_id"].is_null(),
            "{error}"
        );
        assert!(error["message"].is_string(), "{error}");
    }
    errors
}

fn valid_fixtures() -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(fixtures().join("valid"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "eido"))
        .map(|path| path.display().to_string())
        .collect();
    files.sort();
    assert!(files.len() >= 2);
    files
}

#[test]
fn init_creates_a_valid_canonical_project_and_never_overwrites() {
    let dir = scratch("init");
    let output = run(&["init", dir.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let created = json_stdout(&output);
    let path = dir.join("project.eido");
    assert_eq!(created, json!({ "created": path.display().to_string() }));

    let entries: Vec<_> = fs::read_dir(&dir).unwrap().collect();
    assert_eq!(entries.len(), 1);
    let bytes = fs::read(&path).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    let project = load_str(&text).unwrap();
    assert_eq!(
        to_canonical_string(&project).unwrap(),
        text,
        "not canonical"
    );

    let output = run(&["validate", path.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(json_stdout(&output), json!({ "valid": true, "errors": [] }));

    let output = run(&["init", dir.to_str().unwrap(), "--json"]);
    let errors = json_errors(&output, false);
    assert_eq!(errors[0]["code"], "io_error");
    let output = run(&["init", dir.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("error[io_error]"), "{output:?}");
    assert_eq!(
        fs::read(&path).unwrap(),
        bytes,
        "init changed an existing file"
    );
}

#[test]
fn init_text_names_the_created_file() {
    let dir = scratch("init-text").join("nested");
    let output = run(&["init", dir.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output),
        format!("created {}\n", dir.join("project.eido").display())
    );
    assert_eq!(stderr(&output), "");
}

#[test]
fn validate_accepts_every_valid_fixture() {
    for file in valid_fixtures() {
        let output = run(&["validate", &file, "--json"]);
        assert_eq!(output.status.code(), Some(0), "{file}: {output:?}");
        assert_eq!(json_stdout(&output), json!({ "valid": true, "errors": [] }));

        let output = run(&["validate", &file]);
        assert_eq!(output.status.code(), Some(0), "{file}: {output:?}");
        assert_eq!(stdout(&output), format!("{file}: valid\n"));
        assert_eq!(stderr(&output), "");
    }
}

#[test]
fn every_reading_command_reports_an_invalid_project_as_json() {
    let file = fixture("invalid/duplicate_id.eido");
    for command in ["validate", "inspect", "tree"] {
        let output = run(&[command, &file, "--json"]);
        let errors = json_errors(&output, command == "validate");
        let duplicate = errors
            .iter()
            .find(|error| error["code"] == "duplicate_id")
            .unwrap_or_else(|| panic!("{command}: no duplicate_id in {errors:?}"));
        assert!(
            duplicate["path"]
                .as_str()
                .unwrap()
                .starts_with("/compositions/"),
            "{duplicate}"
        );
        assert!(duplicate["node_id"].is_string(), "{duplicate}");
    }
}

#[test]
fn human_mode_puts_problems_on_stderr_only() {
    let file = fixture("invalid/duplicate_id.eido");
    for command in ["validate", "inspect", "tree"] {
        let output = run(&[command, &file]);
        assert_eq!(output.status.code(), Some(1), "{command}: {output:?}");
        assert_eq!(stdout(&output), "", "{command}");
        let json_output = run(&[command, &file, "--json"]);
        let errors = json_errors(&json_output, command == "validate");
        let lines: Vec<&str> = stderr(&output).lines().collect();
        assert_eq!(lines.len(), errors.len(), "{command}: {lines:?}");
        for (line, error) in lines.iter().zip(&errors) {
            let code = error["code"].as_str().unwrap();
            let path = error["path"].as_str().unwrap();
            let message = error["message"].as_str().unwrap();
            assert!(line.starts_with(&format!("error[{code}] {path}")), "{line}");
            assert!(line.ends_with(&format!(": {message}")), "{line}");
            if let Some(node_id) = error["node_id"].as_str() {
                assert!(line.contains(&format!("(node {node_id:?})")), "{line}");
            }
        }
    }
}

#[test]
fn a_missing_file_is_an_io_error() {
    let missing = scratch("missing").join("absent.eido");
    let missing = missing.to_str().unwrap();
    for command in ["validate", "inspect", "tree"] {
        let output = run(&[command, missing, "--json"]);
        let errors = json_errors(&output, command == "validate");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["code"], "io_error");
        assert_eq!(errors[0]["node_id"], Value::Null);
        assert!(errors[0]["message"].as_str().unwrap().contains(missing));

        let output = run(&[command, missing]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(stdout(&output), "");
        assert!(
            stderr(&output).starts_with("error[io_error] "),
            "{output:?}"
        );
    }
}

#[test]
fn a_file_that_is_not_json_is_invalid_json() {
    let dir = scratch("not-json");
    fs::create_dir_all(&dir).unwrap();
    let text = dir.join("text.eido");
    fs::write(&text, "this is not JSON\n").unwrap();
    let binary = dir.join("binary.eido");
    fs::write(&binary, [0xff, 0xfe, 0x00, 0x7b]).unwrap();
    for file in [text, binary] {
        let output = run(&["validate", file.to_str().unwrap(), "--json"]);
        let errors = json_errors(&output, true);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["code"], "invalid_json", "{}", file.display());
    }
}

#[test]
fn a_missing_argument_is_a_usage_error() {
    for args in [
        &["validate"][..],
        &["validate", "--json"],
        &["inspect"],
        &["tree"],
        &["init"],
        &[],
        &["frobnicate"],
        &["schema", "--json"],
        &["patch"],
        &["patch", "project.eido"],
        &["patch", "project.eido", "--json"],
        &["diff"],
        &["diff", "before.eido"],
        &["diff", "before.eido", "--json"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
    }
}

/// A node of the comprehensive fixture, read straight from its JSON.
struct FixtureNode {
    id: String,
    kind: String,
    target: Option<String>,
    children: Vec<FixtureNode>,
}

fn fixture_nodes(nodes: &Value) -> Vec<FixtureNode> {
    nodes
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            let content = &node["content"];
            FixtureNode {
                id: node["id"].as_str().unwrap().to_owned(),
                kind: content["kind"].as_str().unwrap().to_owned(),
                target: content["composition"].as_str().map(str::to_owned),
                children: content
                    .get("children")
                    .map(fixture_nodes)
                    .unwrap_or_default(),
            }
        })
        .collect()
}

fn flatten<'a>(nodes: &'a [FixtureNode], out: &mut Vec<&'a FixtureNode>) {
    for node in nodes {
        out.push(node);
        flatten(&node.children, out);
    }
}

fn comprehensive() -> (String, Value) {
    let file = fixture("valid/comprehensive.eido");
    let document = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    (file, document)
}

#[test]
fn inspect_lists_every_composition_and_node() {
    let (file, document) = comprehensive();
    let output = run(&["inspect", &file, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let inspection = json_stdout(&output);

    let mut total = 0;
    let mut compositions = Vec::new();
    for composition in document["compositions"].as_array().unwrap() {
        let tree = fixture_nodes(&composition["nodes"]);
        let mut nodes = Vec::new();
        flatten(&tree, &mut nodes);
        total += nodes.len();
        compositions.push(json!({
            "id": composition["id"],
            "width": composition["width"],
            "height": composition["height"],
            "frame_rate": composition["frame_rate"],
            "duration": composition["duration"],
            "frame_count": inspection["compositions"][compositions.len()]["frame_count"],
            "node_count": nodes.len(),
            "nodes": nodes
                .iter()
                .map(|node| json!({ "id": node.id, "kind": node.kind }))
                .collect::<Vec<_>>(),
        }));
    }
    assert!(total >= 9);
    let expected = json!({
        "version": document["version"],
        "revision": document["revision"],
        "assets": document["assets"],
        "compositions": compositions,
        "node_count": total,
    });
    assert_eq!(inspection, expected);
    // The main composition is ten seconds at 30000/1001 fps.
    assert_eq!(inspection["compositions"][0]["frame_count"], 300);

    let output = run(&["inspect", &file]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = stdout(&output);
    assert!(text.starts_with("version 1\nrevision 0\n"), "{text}");
    for composition in document["compositions"].as_array().unwrap() {
        let mut nodes = Vec::new();
        let tree = fixture_nodes(&composition["nodes"]);
        flatten(&tree, &mut nodes);
        let id = composition["id"].as_str().unwrap();
        assert!(text.contains(&format!("\ncomposition {id}: ")), "{text}");
        for node in nodes {
            assert!(
                text.contains(&format!("\n  {} {}\n", node.kind, node.id)),
                "{text}"
            );
        }
    }
    assert!(text.ends_with(&format!("nodes {total}\n")), "{text}");
}

fn expected_tree_text(nodes: &[FixtureNode], depth: usize, out: &mut String) {
    for node in nodes {
        out.push_str(&"  ".repeat(depth));
        out.push_str(&format!("{} {}", node.kind, node.id));
        if let Some(target) = &node.target {
            out.push_str(&format!(" -> {target}"));
        }
        out.push('\n');
        expected_tree_text(&node.children, depth + 1, out);
    }
}

fn expected_tree_json(nodes: &[FixtureNode]) -> Value {
    nodes
        .iter()
        .map(|node| {
            let mut value = json!({ "id": node.id, "kind": node.kind });
            if let Some(target) = &node.target {
                value["composition"] = json!(target);
            }
            value["children"] = expected_tree_json(&node.children);
            value
        })
        .collect()
}

#[test]
fn tree_shows_the_hierarchy_indented_and_as_json() {
    let (file, document) = comprehensive();
    let mut text = String::new();
    let mut compositions = Vec::new();
    let mut nested = false;
    for composition in document["compositions"].as_array().unwrap() {
        let nodes = fixture_nodes(&composition["nodes"]);
        nested |= nodes.iter().any(|node| !node.children.is_empty());
        text.push_str(&format!(
            "composition {}\n",
            composition["id"].as_str().unwrap()
        ));
        expected_tree_text(&nodes, 1, &mut text);
        compositions.push(json!({
            "id": composition["id"],
            "nodes": expected_tree_json(&nodes),
        }));
    }
    assert!(nested, "the fixture should have a group with children");

    let output = run(&["tree", &file]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stdout(&output), text);
    assert_eq!(stderr(&output), "");

    let output = run(&["tree", &file, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        json_stdout(&output),
        json!({ "compositions": compositions })
    );
}

#[test]
fn schema_is_the_library_schema() {
    let output = run(&["schema"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stdout(&output), json_schema_string());
    let schema = json_stdout(&output);
    assert!(schema.get("$schema").is_some());
    assert_eq!(schema, json_schema());
    let text = stdout(&output);
    for member in ["letter_spacing", "font_weight", "\"semibold\""] {
        assert!(text.contains(member), "the schema has no {member}");
    }
}

#[test]
fn output_is_byte_for_byte_repeatable() {
    let (file, _) = comprehensive();
    let invalid = fixture("invalid/duplicate_id.eido");
    for args in [
        &["schema"][..],
        &["validate", &file, "--json"],
        &["inspect", &file],
        &["inspect", &file, "--json"],
        &["tree", &file],
        &["tree", &file, "--json"],
        &["validate", &invalid],
        &["validate", &invalid, "--json"],
    ] {
        let first = run(args);
        let second = run(args);
        assert_eq!(first.stdout, second.stdout, "{args:?}");
        assert_eq!(first.stderr, second.stderr, "{args:?}");
        assert_eq!(first.status.code(), second.status.code(), "{args:?}");
    }
}

#[test]
fn a_closed_stdout_does_not_panic() {
    let mut child = Command::new(BIN)
        .arg("schema")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
}

/// Runs `inspect --time <time> --json` on the comprehensive fixture and
/// returns the evaluated scene.
fn evaluate_at(time: &str) -> Value {
    let (file, _) = comprehensive();
    let output = run(&["inspect", &file, "--time", time, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{time}: {output:?}");
    assert_eq!(stderr(&output), "", "{time}");
    json_stdout(&output)
}

/// The node with `id` in an evaluated scene.
fn scene_node<'a>(scene: &'a Value, id: &str) -> &'a Value {
    scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("no node {id} in {scene}"))
}

#[test]
fn inspect_time_prints_the_evaluated_scene() {
    let scene = evaluate_at("1.25");
    let keys: Vec<&str> = scene
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["composition", "height", "nodes", "time", "width"]);
    assert_eq!(scene["composition"], "main");
    assert_eq!(scene["time"], "5/4");
    assert_eq!(scene["width"], 1920);
    assert_eq!(scene["height"], 1080);

    let caption = scene_node(&scene, "caption");
    assert_eq!(caption["visible"], true);
    assert_eq!(caption["opacity"], 0.5);
    let caption = scene_node(&evaluate_at("1.5"), "caption").clone();
    assert_eq!(caption["visible"], true);
    assert_eq!(caption["opacity"], 1.0);
    for time in ["0.5", "4.5"] {
        assert_eq!(
            scene_node(&evaluate_at(time), "caption")["visible"],
            false,
            "{time}"
        );
    }
}

#[test]
fn inspect_time_values_change_between_timestamps() {
    let at_0 = scene_node(&evaluate_at("0"), "stage").clone();
    let at_1 = scene_node(&evaluate_at("1"), "stage").clone();
    let at_2 = scene_node(&evaluate_at("2"), "stage").clone();
    assert_eq!(at_0["position"]["x"], 560.0);
    assert_eq!(at_2["position"]["x"], 960.0);
    let middle = at_1["position"]["x"].as_f64().unwrap();
    assert!((middle - 760.0).abs() < 1e-6, "{middle}");
    assert_ne!(at_0["transform"], at_2["transform"]);
    assert_eq!(at_0["transform"].as_array().unwrap().len(), 6);
}

#[test]
fn inspect_time_shows_nested_content_from_its_exact_start() {
    // At 30000/1001 fps, frame 59 is just before the instance's offset of
    // 2 s and frame 60 (1001/500 s) is the first frame at or after it.
    let before = evaluate_at("59059/30000");
    let title = scene_node(&before, "intro_title");
    assert_eq!(title["visible"], false);
    assert_eq!(title["instance_path"], json!(["intro_instance"]));
    let after = evaluate_at("1001/500");
    let title = scene_node(&after, "intro_title");
    assert_eq!(title["visible"], true);
    assert_eq!(title["local_time"], "1/500");
}

#[test]
fn inspect_time_is_exact_and_repeatable() {
    let (file, _) = comprehensive();
    let fraction = run(&["inspect", &file, "--time", "1001/500", "--json"]);
    let decimal = run(&["inspect", &file, "--time", "2.002", "--json"]);
    assert_eq!(fraction.status.code(), Some(0), "{fraction:?}");
    assert_eq!(fraction.stdout, decimal.stdout);
    for args in [
        &["inspect", &file, "--time", "1.25", "--json"][..],
        &["inspect", &file, "--time", "1.25"],
        &["inspect", &file, "--time", "1", "--composition", "intro"],
    ] {
        let first = run(args);
        let second = run(args);
        assert_eq!(first.status.code(), Some(0), "{args:?}: {first:?}");
        assert_eq!(first.stdout, second.stdout, "{args:?}");
        assert_eq!(first.stderr, second.stderr, "{args:?}");
    }
}

#[test]
fn inspect_time_reports_evaluation_errors() {
    let (file, _) = comprehensive();
    for (args, code, path) in [
        (
            &["--time", "10"][..],
            "time_out_of_range",
            "/compositions/0",
        ),
        (&["--time=-1"], "time_out_of_range", "/compositions/0"),
        (
            &["--time", "1", "--composition", "nope"],
            "unknown_composition",
            "",
        ),
    ] {
        let mut json_args = vec!["inspect", file.as_str(), "--json"];
        json_args.extend_from_slice(args);
        let output = run(&json_args);
        assert!(!stderr(&output).contains("panicked"), "{output:?}");
        let errors = json_errors(&output, false);
        assert_eq!(errors.len(), 1, "{args:?}: {errors:?}");
        assert_eq!(errors[0]["code"], code, "{args:?}");
        assert_eq!(errors[0]["path"], path, "{args:?}");
        assert_eq!(errors[0]["node_id"], Value::Null, "{args:?}");
        assert!(
            !errors[0]["message"].as_str().unwrap().is_empty(),
            "{args:?}"
        );

        let mut text_args = vec!["inspect", file.as_str()];
        text_args.extend_from_slice(args);
        let output = run(&text_args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        let lines: Vec<&str> = stderr(&output).lines().collect();
        assert_eq!(lines.len(), 1, "{args:?}: {lines:?}");
        assert!(
            lines[0].starts_with(&format!("error[{code}] ")),
            "{lines:?}"
        );
    }
}

#[test]
fn inspect_time_rejects_bad_arguments() {
    let (file, _) = comprehensive();
    for args in [
        &["inspect", &file, "--time", "abc", "--json"][..],
        &["inspect", &file, "--time", "1.5e3"],
        &["inspect", &file, "--composition", "main"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(!stderr(&output).contains("panicked"), "{args:?}");
    }
}

#[test]
fn inspect_time_text_lists_every_node() {
    let (file, _) = comprehensive();
    let scene = evaluate_at("1.25");
    let output = run(&["inspect", &file, "--time", "1.25"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some("composition main at 5/4 s, 1920x1080, 9 nodes")
    );
    let nodes = scene["nodes"].as_array().unwrap();
    let lines: Vec<&str> = lines.collect();
    assert_eq!(lines.len(), nodes.len(), "{text}");
    for (line, node) in lines.iter().zip(nodes) {
        let mut name = format!(
            "{}{} {}",
            "  ".repeat(usize::try_from(node["depth"].as_u64().unwrap()).unwrap()),
            node["kind"].as_str().unwrap(),
            node["id"].as_str().unwrap()
        );
        let path: Vec<&str> = node["instance_path"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect();
        if !path.is_empty() {
            name.push_str(&format!(" (in {})", path.join("/")));
        }
        let visibility = if node["visible"] == true {
            "visible"
        } else {
            "hidden"
        };
        assert!(
            line.starts_with(&format!(
                "{name}: {visibility}, opacity {}, transform [",
                node["opacity"].as_f64().unwrap()
            )),
            "{line}"
        );
    }
    assert!(
        text.contains("  text caption: visible, opacity 0.5, "),
        "{text}"
    );
    assert!(
        text.contains("  text intro_title (in intro_instance): hidden, "),
        "{text}"
    );
    assert!(
        text.contains(concat!(
            r#", text "Eidorythm é → 时间", font inter, weight regular, size 64, "#,
            "letter spacing 0, color rgba(1 1 1 1)\n"
        )),
        "{text}"
    );
    assert!(
        text.contains(concat!(
            r#", text "Intro", font (built-in), weight semibold, size 48, "#,
            "letter spacing 6, color rgba(0.9 0.9 0.9 1)\n"
        )),
        "{text}"
    );
}

/// A node of a test project at `(x, y)` with no rotation, scaling, clip or
/// timing, showing `content`.
fn test_node(id: &str, x: f64, y: f64, content: &Value) -> Value {
    json!({
        "id": id,
        "transform": {
            "anchor": { "static": { "x": 0.0, "y": 0.0 } },
            "position": { "static": { "x": x, "y": y } },
            "scale": { "static": { "x": 1.0, "y": 1.0 } },
            "rotation": { "static": 0.0 },
        },
        "opacity": { "static": 1.0 },
        "clip": null,
        "time_offset": "0",
        "repeat": null,
        "visibility": [],
        "content": content,
    })
}

/// A solid `rect` node content of the given size and color.
fn rect_content(width: f64, height: f64, [r, g, b]: [f64; 3]) -> Value {
    json!({
        "kind": "rect",
        "size": { "static": { "width": width, "height": height } },
        "fill": { "static": { "r": r, "g": g, "b": b, "a": 1.0 } },
        "stroke": null,
    })
}

/// Writes `<dir>/project.eido` with one 2 s, 10 fps composition `main` of
/// `width` x `height`, the given assets and nodes, checks that it validates
/// and returns its path.
fn write_test_project(
    dir: &Path,
    width: u32,
    height: u32,
    assets: &Value,
    nodes: &Value,
) -> String {
    fs::create_dir_all(dir).unwrap();
    let project = json!({
        "version": 1,
        "revision": 0,
        "assets": assets,
        "compositions": [{
            "id": "main",
            "width": width,
            "height": height,
            "frame_rate": "10",
            "duration": "2",
            "nodes": nodes,
        }],
    });
    let path = dir.join("project.eido");
    fs::write(&path, serde_json::to_string_pretty(&project).unwrap()).unwrap();
    let output = run(&["validate", path.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    path.display().to_string()
}

/// A valid 64 x 48 project: a dark background, a red square and a line of
/// text in the bundled font.
fn small_project(dir: &Path) -> String {
    write_test_project(
        dir,
        64,
        48,
        &json!([]),
        &json!([
            test_node(
                "background",
                0.0,
                0.0,
                &rect_content(64.0, 48.0, [0.1, 0.1, 0.2])
            ),
            test_node(
                "square",
                8.0,
                8.0,
                &rect_content(16.0, 16.0, [0.9, 0.1, 0.1])
            ),
            test_node(
                "label",
                30.0,
                20.0,
                &json!({
                    "kind": "text",
                    "text": "Hi",
                    "font": null,
                    "font_weight": "regular",
                    "font_size": { "static": 16.0 },
                    "letter_spacing": { "static": 0.0 },
                    "color": { "static": { "r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0 } },
                }),
            ),
        ]),
    )
}

/// The width, height, bit depth and color type from the IHDR chunk of a PNG,
/// after checking its signature.
fn png_header(bytes: &[u8]) -> (u32, u32, u8, u8) {
    assert_eq!(bytes[..8], [137, 80, 78, 71, 13, 10, 26, 10], "not a PNG");
    assert_eq!(&bytes[12..16], b"IHDR");
    let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (word(16), word(20), bytes[24], bytes[25])
}

/// Asserts a failed `frame` run writing to `output`: exit code 1 with exactly
/// one JSON error of `code` under `--json`, one `error[code]` line on stderr
/// and no panic in human mode, and no file at `output` either way. Returns
/// the JSON error.
fn assert_frame_fails(args: &[&str], output: &Path, code: &str) -> Value {
    let mut json_args = vec!["frame", "--backend", "cpu"];
    json_args.extend_from_slice(args);
    json_args.extend_from_slice(&["--output", output.to_str().unwrap(), "--json"]);
    let result = run(&json_args);
    let errors = json_errors(&result, false);
    assert_eq!(errors.len(), 1, "{args:?}: {errors:?}");
    assert_eq!(errors[0]["code"], code, "{args:?}: {errors:?}");
    assert!(
        !errors[0]["message"].as_str().unwrap().is_empty(),
        "{args:?}"
    );
    assert!(!output.exists(), "{args:?}: {} exists", output.display());

    let text_args = &json_args[..json_args.len() - 1];
    let result = run(text_args);
    assert_eq!(result.status.code(), Some(1), "{args:?}: {result:?}");
    assert_eq!(stdout(&result), "", "{args:?}");
    assert!(!stderr(&result).contains("panicked"), "{result:?}");
    let lines: Vec<&str> = stderr(&result).lines().collect();
    assert_eq!(lines.len(), 1, "{args:?}: {lines:?}");
    assert!(
        lines[0].starts_with(&format!("error[{code}] ")),
        "{lines:?}"
    );
    assert!(!output.exists(), "{args:?}: {} exists", output.display());
    errors[0].clone()
}

#[test]
fn frame_writes_a_png_and_reports_the_cpu_backend() {
    let dir = scratch("frame-png");
    let project = small_project(&dir);
    let png = dir.join("out.png");
    let output = run(&[
        "frame",
        "--backend",
        "cpu",
        &project,
        "--time",
        "1.5",
        "--output",
        png.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    assert!(
        !stdout(&output).to_lowercase().contains("gpu"),
        "{}",
        stdout(&output)
    );
    assert_eq!(
        json_stdout(&output),
        json!({
            "output": png.display().to_string(),
            "composition": "main",
            "time": "3/2",
            "width": 64,
            "height": 48,
            "backend": { "name": "vello_cpu", "kind": "cpu" },
        })
    );
    let bytes = fs::read(&png).unwrap();
    // 8-bit samples of color type 6, RGBA.
    assert_eq!(png_header(&bytes), (64, 48, 8, 6));
    // Only the project and the PNG are left, no temporary file.
    let entries: Vec<_> = fs::read_dir(&dir).unwrap().collect();
    assert_eq!(entries.len(), 2, "{entries:?}");
}

#[test]
fn frame_text_names_file_size_and_backend() {
    let dir = scratch("frame-text");
    let project = small_project(&dir);
    let png = dir.join("out.png");
    let output = run(&[
        "frame",
        "--backend",
        "cpu",
        &project,
        "--time",
        "0",
        "--output",
        png.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    assert_eq!(
        stdout(&output),
        format!(
            "wrote {} (64x48, backend vello_cpu on the CPU)\n",
            png.display()
        )
    );
    assert!(png.is_file());
}

#[test]
fn frame_resolution_override() {
    let dir = scratch("frame-size");
    let project = small_project(&dir);
    for (width, height) in [(128, 96), (20, 50), (1, 1)] {
        let png = dir.join(format!("{width}x{height}.png"));
        let output = run(&[
            "frame",
            "--backend",
            "cpu",
            &project,
            "--time",
            "1",
            "--width",
            &width.to_string(),
            "--height",
            &height.to_string(),
            "--output",
            png.to_str().unwrap(),
            "--json",
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let report = json_stdout(&output);
        assert_eq!(report["width"], width);
        assert_eq!(report["height"], height);
        assert_eq!(png_header(&fs::read(&png).unwrap()), (width, height, 8, 6));
    }
}

#[test]
fn frame_composition_option() {
    let (file, _) = comprehensive();
    let dir = scratch("frame-composition");
    fs::create_dir_all(&dir).unwrap();
    let png = dir.join("intro.png");
    let output = run(&[
        "frame",
        "--backend",
        "cpu",
        &file,
        "--composition",
        "intro",
        "--time",
        "1",
        "--output",
        png.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report = json_stdout(&output);
    assert_eq!(report["composition"], "intro");
    assert_eq!(report["width"], 640);
    assert_eq!(report["height"], 360);
    assert_eq!(png_header(&fs::read(&png).unwrap()), (640, 360, 8, 6));

    let error = assert_frame_fails(
        &[&file, "--composition", "nope", "--time", "1"],
        &dir.join("nope.png"),
        "unknown_composition",
    );
    assert_eq!(error["path"], "");
}

#[test]
fn frame_is_byte_for_byte_repeatable() {
    let dir = scratch("frame-repeat");
    let project = small_project(&dir);
    let render = |name: &str| {
        let png = dir.join(name);
        let output = run(&[
            "frame",
            "--backend",
            "cpu",
            &project,
            "--time",
            "1/3",
            "--output",
            png.to_str().unwrap(),
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        fs::read(&png).unwrap()
    };
    let first = render("a.png");
    assert_eq!(first, render("b.png"));
    // Rendering onto an existing file replaces it, here with the same bytes.
    assert_eq!(first, render("a.png"));
}

#[test]
fn frame_missing_asset_is_a_structured_error() {
    let (file, _) = comprehensive();
    let dir = scratch("frame-missing-asset");
    fs::create_dir_all(&dir).unwrap();
    let error = assert_frame_fails(
        &[&file, "--time", "1"],
        &dir.join("main.png"),
        "asset_unreadable",
    );
    let message = error["message"].as_str().unwrap();
    let (path, index) = if message.contains("\"logo\"") {
        ("assets/logo.png", 0)
    } else {
        assert!(message.contains("\"inter\""), "{message}");
        ("fonts/Inter-Regular.ttf", 1)
    };
    assert!(message.contains(path), "{message}");
    assert_eq!(error["path"], format!("/assets/{index}"));
}

#[test]
fn frame_undecodable_asset_is_a_structured_error() {
    let dir = scratch("frame-bad-asset");
    let project = write_test_project(
        &dir,
        64,
        48,
        &json!([{ "id": "picture", "kind": "image", "path": "picture.png" }]),
        &json!([test_node(
            "photo",
            0.0,
            0.0,
            &json!({
                "kind": "image",
                "asset": "picture",
                "size": { "static": { "width": 32.0, "height": 32.0 } },
            }),
        )]),
    );
    fs::write(dir.join("picture.png"), b"this is not a PNG file").unwrap();
    let error = assert_frame_fails(
        &[&project, "--time", "0"],
        &dir.join("out.png"),
        "asset_decode_failed",
    );
    assert_eq!(error["path"], "/assets/0");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("\"picture\""), "{message}");
    assert!(message.contains("picture.png"), "{message}");
}

#[test]
fn frame_unwritable_output_is_an_io_error() {
    let dir = scratch("frame-unwritable");
    let project = small_project(&dir);

    let missing_parent = dir.join("no-such-dir").join("out.png");
    let error = assert_frame_fails(&[&project, "--time", "0"], &missing_parent, "io_error");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains(missing_parent.to_str().unwrap()),
        "{message}"
    );
    assert!(!dir.join("no-such-dir").exists());

    // A directory as the output is refused and left in place with its
    // contents.
    let directory = dir.join("taken");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("keep.txt"), "keep").unwrap();
    let directory_arg = directory.to_str().unwrap();
    let output = run(&[
        "frame",
        "--backend",
        "cpu",
        &project,
        "--time",
        "0",
        "--output",
        directory_arg,
        "--json",
    ]);
    let errors = json_errors(&output, false);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "io_error");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains(directory_arg), "{message}");
    let output = run(&[
        "frame",
        &project,
        "--backend",
        "cpu",
        "--time",
        "0",
        "--output",
        directory_arg,
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(!stderr(&output).contains("panicked"), "{output:?}");
    assert!(
        stderr(&output).starts_with("error[io_error] "),
        "{output:?}"
    );
    assert!(directory.is_dir());
    assert_eq!(
        fs::read_to_string(directory.join("keep.txt")).unwrap(),
        "keep"
    );
    // No temporary file is left next to either output.
    let mut entries: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    entries.sort();
    assert_eq!(entries, ["project.eido", "taken"]);
}

#[test]
fn frame_time_out_of_range() {
    let dir = scratch("frame-time");
    let project = small_project(&dir);
    for time in ["--time=2", "--time=-1"] {
        let error =
            assert_frame_fails(&[&project, time], &dir.join("out.png"), "time_out_of_range");
        assert_eq!(error["path"], "/compositions/0", "{time}");
    }
}

#[test]
fn frame_rejects_out_of_limit_size() {
    let dir = scratch("frame-limit");
    let project = small_project(&dir);
    for [width, height] in [["8192", "8192"], ["8193", "1"], ["0", "10"]] {
        let error = assert_frame_fails(
            &[
                &project, "--time", "0", "--width", width, "--height", height,
            ],
            &dir.join("out.png"),
            "limit_canvas_size",
        );
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(&format!("{width}x{height}")), "{message}");
    }
}

#[test]
fn frame_rejects_bad_arguments() {
    let dir = scratch("frame-arguments");
    let project = small_project(&dir);
    let png = dir.join("out.png");
    let png = png.to_str().unwrap();
    for args in [
        &[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--output",
            png,
            "--json",
        ][..],
        &[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--time",
            "1",
            "--json",
        ],
        &[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--time",
            "1",
            "--output",
            png,
            "--width",
            "10",
        ],
        &[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--time",
            "1",
            "--output",
            png,
            "--height",
            "10",
        ],
        &[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--time",
            "abc",
            "--output",
            png,
            "--json",
        ],
        &[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--time",
            "1.5e3",
            "--output",
            png,
        ],
        &["frame", "--backend", "cpu", "--time", "1", "--output", png],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(!stderr(&output).contains("panicked"), "{args:?}");
        assert!(!Path::new(png).exists(), "{args:?}");
    }
}

/// The flagship project, `examples/flagship.eido`.
fn flagship() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flagship.eido")
        .display()
        .to_string()
}

#[test]
fn frame_flagship_reports_size_time_and_backend() {
    let dir = scratch("frame-flagship");
    fs::create_dir_all(&dir).unwrap();
    let png = dir.join("flagship.png");
    let output = run(&[
        "frame",
        "--backend",
        "cpu",
        &flagship(),
        "--time",
        "2.5",
        "--output",
        png.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    assert!(
        !stdout(&output).to_lowercase().contains("gpu"),
        "{}",
        stdout(&output)
    );
    assert_eq!(
        json_stdout(&output),
        json!({
            "output": png.display().to_string(),
            "composition": "flagship",
            "time": "5/2",
            "width": 1920,
            "height": 1080,
            "backend": { "name": "vello_cpu", "kind": "cpu" },
        })
    );
    assert_eq!(png_header(&fs::read(&png).unwrap()), (1920, 1080, 8, 6));
}

#[test]
fn frame_flagship_time_out_of_range() {
    let dir = scratch("frame-flagship-time");
    fs::create_dir_all(&dir).unwrap();
    let flagship = flagship();
    // The composition lasts 10 s, so 10 is just past its last instant.
    for time in [&["--time", "10"][..], &["--time=-1"]] {
        let mut args = vec![flagship.as_str()];
        args.extend_from_slice(time);
        args.extend_from_slice(&["--width", "480", "--height", "270"]);
        let error = assert_frame_fails(&args, &dir.join("out.png"), "time_out_of_range");
        assert_eq!(error["path"], "/compositions/0", "{time:?}");
    }
}

/// The sorted names of the entries of `dir`.
fn entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The file names a PNG sequence of the frames `range` has.
fn sequence_names(range: std::ops::Range<u64>) -> Vec<String> {
    range.map(|index| format!("frame_{index:06}.png")).collect()
}

/// Runs `render <project> --backend cpu <args> --output <output> --json`.
fn render_json(project: &str, args: &[&str], output: &Path) -> Output {
    let mut all = vec!["render", project, "--backend", "cpu"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--output", output.to_str().unwrap(), "--json"]);
    run(&all)
}

/// Asserts a successful `--json` render and returns its report.
fn render_report(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(output), "", "a successful render prints no progress");
    json_stdout(output)
}

/// Asserts a `render` with `args` writing to `output` fails with exactly one
/// error of `code`, as JSON and as one `error[code]` line, and writes no
/// file or directory at `output`. Returns the JSON error.
fn assert_render_fails(project: &str, args: &[&str], output: &Path, code: &str) -> Value {
    let result = render_json(project, args, output);
    let errors = json_errors(&result, false);
    assert_eq!(errors.len(), 1, "{args:?}: {errors:?}");
    assert_eq!(errors[0]["code"], code, "{args:?}: {errors:?}");
    assert!(!output.exists(), "{args:?}: {} exists", output.display());

    let mut text_args = vec!["render", project, "--backend", "cpu"];
    text_args.extend_from_slice(args);
    text_args.extend_from_slice(&["--output", output.to_str().unwrap()]);
    let result = run(&text_args);
    assert_eq!(result.status.code(), Some(1), "{args:?}: {result:?}");
    assert_eq!(stdout(&result), "", "{args:?}");
    let lines: Vec<&str> = stderr(&result).lines().collect();
    assert_eq!(lines.len(), 1, "{args:?}: {lines:?}");
    assert!(
        lines[0].starts_with(&format!("error[{code}] ")),
        "{lines:?}"
    );
    assert!(!output.exists(), "{args:?}: {} exists", output.display());
    errors[0].clone()
}

#[test]
fn render_writes_a_png_sequence() {
    let dir = scratch("render-sequence");
    let project = small_project(&dir);
    let sequence = dir.join("seq");
    let report = render_report(&render_json(&project, &[], &sequence));
    // The project lasts 2 s at 10 fps.
    assert_eq!(
        report,
        json!({
            "output": sequence.display().to_string(),
            "format": "png_sequence",
            "composition": "main",
            "width": 64,
            "height": 48,
            "frame_rate": "10",
            "frame_count": 20,
            "backend": { "name": "vello_cpu", "kind": "cpu" },
        })
    );
    assert_eq!(entry_names(&sequence), sequence_names(0..20));
    for name in entry_names(&sequence) {
        let bytes = fs::read(sequence.join(&name)).unwrap();
        assert_eq!(png_header(&bytes), (64, 48, 8, 6), "{name}");
    }
    assert_ne!(
        fs::read(sequence.join("frame_000000.png")).unwrap(),
        Vec::<u8>::new()
    );

    let text = dir.join("seq-text");
    let output = run(&[
        "render",
        &project,
        "--backend",
        "cpu",
        "--frames",
        "0..1",
        "--output",
        text.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    assert_eq!(
        stdout(&output),
        format!(
            "wrote {} (1 frame, 64x48, 10 fps, backend vello_cpu on the CPU)\n",
            text.display()
        )
    );
    assert_eq!(entry_names(&text), sequence_names(0..1));
}

#[test]
fn render_text_counts_frames() {
    let dir = scratch("render-text");
    let project = small_project(&dir);
    let sequence = dir.join("seq");
    let output = run(&[
        "render",
        &project,
        "--backend",
        "cpu",
        "--duration",
        "0.5",
        "--output",
        sequence.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    assert_eq!(
        stdout(&output),
        format!(
            "wrote {} (5 frames, 64x48, 10 fps, backend vello_cpu on the CPU)\n",
            sequence.display()
        )
    );
}

#[test]
fn render_fps_and_duration() {
    let dir = scratch("render-fps-duration");
    let project = small_project(&dir);
    for (name, args, frame_rate, frames) in [
        ("fps", &["--fps", "30"][..], "30", 60),
        ("duration", &["--duration", "0.5"], "10", 5),
        ("both", &["--duration", "1/2", "--fps", "30"], "30", 15),
        (
            "ntsc",
            &["--fps", "30000/1001", "--duration", "1"],
            "30000/1001",
            30,
        ),
        ("partial", &["--duration", "0.25"], "10", 3),
    ] {
        let sequence = dir.join(name);
        let report = render_report(&render_json(&project, args, &sequence));
        assert_eq!(report["frame_rate"], frame_rate, "{name}");
        assert_eq!(report["frame_count"], frames, "{name}");
        assert_eq!(entry_names(&sequence), sequence_names(0..frames), "{name}");
    }
}

#[test]
fn render_frame_range_keeps_frame_indices() {
    let dir = scratch("render-frames");
    let project = small_project(&dir);
    let sequence = dir.join("seq");
    let report = render_report(&render_json(&project, &["--frames", "5..8"], &sequence));
    assert_eq!(report["frame_count"], 3);
    assert_eq!(entry_names(&sequence), sequence_names(5..8));

    // The last frame of the composition is 19.
    let sequence = dir.join("end");
    let report = render_report(&render_json(&project, &["--frames", "19..20"], &sequence));
    assert_eq!(report["frame_count"], 1);
    assert_eq!(entry_names(&sequence), sequence_names(19..20));
}

#[test]
fn render_resolution_override() {
    let dir = scratch("render-size");
    let project = small_project(&dir);
    let sequence = dir.join("seq");
    let report = render_report(&render_json(
        &project,
        &["--width", "32", "--height", "24", "--frames", "0..2"],
        &sequence,
    ));
    assert_eq!(
        (report["width"].clone(), report["height"].clone()),
        (json!(32), json!(24))
    );
    for name in sequence_names(0..2) {
        let bytes = fs::read(sequence.join(&name)).unwrap();
        assert_eq!(png_header(&bytes), (32, 24, 8, 6), "{name}");
    }
}

#[test]
fn render_sequence_frames_match_the_frame_command() {
    let dir = scratch("render-matches-frame");
    let project = small_project(&dir);
    for (name, args, index, time) in [
        ("composition-rate", &["--frames", "3..4"][..], 3, "3/10"),
        (
            "output-rate",
            &["--fps", "30", "--frames", "7..8"],
            7,
            "7/30",
        ),
    ] {
        let sequence = dir.join(name);
        render_report(&render_json(&project, args, &sequence));
        let png = dir.join(format!("{name}.png"));
        let output = run(&[
            "frame",
            &project,
            "--backend",
            "cpu",
            "--time",
            time,
            "--output",
            png.to_str().unwrap(),
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            fs::read(sequence.join(format!("frame_{index:06}.png"))).unwrap(),
            fs::read(&png).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn render_range_outside_the_composition_is_refused() {
    let dir = scratch("render-range");
    let project = small_project(&dir);
    for args in [
        &["--frames", "18..21"][..],
        &["--frames", "20..21"],
        &["--frames", "4..4"],
        &["--frames", "5..2"],
        &["--duration", "3"],
        &["--duration", "0"],
        &["--duration=-1"],
        &["--fps", "30", "--frames", "0..61"],
    ] {
        let error = assert_render_fails(&project, args, &dir.join("seq"), "time_out_of_range");
        assert!(!error["message"].as_str().unwrap().is_empty(), "{args:?}");
    }
    assert_eq!(entry_names(&dir), ["project.eido"]);
}

#[test]
fn render_rejects_bad_arguments() {
    let dir = scratch("render-arguments");
    let project = small_project(&dir);
    let sequence = dir.join("seq");
    let sequence = sequence.to_str().unwrap();
    for args in [
        &["--duration", "1", "--frames", "0..2", "--output", sequence][..],
        &["--frames", "0-2", "--output", sequence],
        &["--frames", "..3", "--output", sequence],
        &["--frames", "1..", "--output", sequence],
        &["--frames", "a..b", "--output", sequence],
        &["--frames=-1..3", "--output", sequence],
        &["--frames", "0..2..4", "--output", sequence],
        &["--frames", "99999999999999999999..1", "--output", sequence],
        &["--fps", "0", "--output", sequence],
        &["--fps=-30", "--output", sequence],
        &["--fps", "abc", "--output", sequence],
        &["--fps", "30/0", "--output", sequence],
        &["--duration", "abc", "--output", sequence],
        &["--width", "10", "--output", sequence],
        &["--height", "10", "--output", sequence],
        &["--frames", "0..2"],
    ] {
        let mut all = vec!["render", project.as_str(), "--backend", "cpu"];
        all.extend_from_slice(args);
        for json in [false, true] {
            if json {
                all.push("--json");
            }
            let output = run(&all);
            assert_eq!(output.status.code(), Some(2), "{all:?}: {output:?}");
            assert_eq!(stdout(&output), "", "{all:?}");
            assert!(!stderr(&output).contains("panicked"), "{all:?}");
        }
    }
    assert_eq!(entry_names(&dir), ["project.eido"]);
}

#[test]
fn render_rejects_an_oversized_canvas() {
    let dir = scratch("render-limit");
    let project = small_project(&dir);
    for output in [dir.join("seq"), dir.join("big.mp4")] {
        let error = assert_render_fails(
            &project,
            &["--width", "6144", "--height", "6144", "--frames", "0..1"],
            &output,
            "limit_canvas_size",
        );
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("6144x6144"), "{message}");
    }
    assert_eq!(entry_names(&dir), ["project.eido"]);
}

#[test]
fn render_refuses_an_odd_mp4_size_but_not_a_sequence() {
    let dir = scratch("render-odd");
    let project = small_project(&dir);
    let error = assert_render_fails(
        &project,
        &["--width", "33", "--height", "24", "--frames", "0..2"],
        &dir.join("odd.mp4"),
        "value_out_of_range",
    );
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("even"), "{message}");
    assert!(message.contains("33x24"), "{message}");
    assert_eq!(entry_names(&dir), ["project.eido"]);

    let sequence = dir.join("odd");
    let report = render_report(&render_json(
        &project,
        &["--width", "33", "--height", "24", "--frames", "0..2"],
        &sequence,
    ));
    assert_eq!(report["width"], 33);
    assert_eq!(entry_names(&sequence), sequence_names(0..2));
}

#[test]
fn render_mp4_without_ffmpeg_is_a_structured_error() {
    let dir = scratch("render-no-ffmpeg");
    let project = small_project(&dir);
    let video = dir.join("out.mp4");
    let video_arg = video.to_str().unwrap();
    let empty = OsStr::new("");
    let base = ["render", &project, "--backend", "cpu", "--frames", "0..3"];

    let mut args = base.to_vec();
    args.extend_from_slice(&["--output", video_arg, "--json"]);
    let output = run_with_path(&args, empty);
    let errors = json_errors(&output, false);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "ffmpeg_not_found");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("FFmpeg"), "{message}");

    args.pop();
    let output = run_with_path(&args, empty);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).starts_with("error[ffmpeg_not_found] "),
        "{output:?}"
    );
    // No video and no temporary file.
    assert_eq!(entry_names(&dir), ["project.eido"]);

    let sequence = dir.join("seq");
    let mut args = base.to_vec();
    args.extend_from_slice(&["--output", sequence.to_str().unwrap(), "--json"]);
    let output = run_with_path(&args, empty);
    let report = render_report(&output);
    assert_eq!(report["format"], "png_sequence");
    assert_eq!(entry_names(&sequence), sequence_names(0..3));
}

#[cfg(unix)]
#[test]
fn render_mp4_with_a_failing_ffmpeg_leaves_no_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = scratch("render-ffmpeg-fails");
    let project = small_project(&dir);
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let ffmpeg = bin.join("ffmpeg");
    fs::write(
        &ffmpeg,
        "#!/bin/sh\necho 'stand-in encoder failure' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();

    let video = dir.join("out.mp4");
    let output = run_with_path(
        &[
            "render",
            &project,
            "--backend",
            "cpu",
            "--frames",
            "0..3",
            "--output",
            video.to_str().unwrap(),
            "--json",
        ],
        bin.as_os_str(),
    );
    let errors = json_errors(&output, false);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "ffmpeg_failed");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("FFmpeg"), "{message}");
    assert!(!video.exists());
    // No temporary file is left beside the output.
    assert_eq!(entry_names(&dir), ["bin", "project.eido"]);
}

/// The `ffmpeg` program on this process's `PATH`, if any.
fn ffmpeg_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("ffmpeg"))
        .find(|candidate| candidate.is_file())
}

#[test]
fn render_mp4_with_ffmpeg() {
    if ffmpeg_on_path().is_none() {
        eprintln!("SKIPPED render_mp4_with_ffmpeg: no ffmpeg on PATH");
        return;
    }
    let dir = scratch("render-mp4");
    let project = small_project(&dir);
    let video = dir.join("out.mp4");
    let report = render_report(&render_json(&project, &[], &video));
    assert_eq!(
        report,
        json!({
            "output": video.display().to_string(),
            "format": "mp4",
            "composition": "main",
            "width": 64,
            "height": 48,
            "frame_rate": "10",
            "frame_count": 20,
            "backend": { "name": "vello_cpu", "kind": "cpu" },
        })
    );
    let bytes = fs::read(&video).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp", "not an MP4 file");
    assert_eq!(entry_names(&dir), ["out.mp4", "project.eido"]);
}

/// The small `benchmark` workload of the tests: two frames at 320x180.
const SMALL_BENCHMARK: [&str; 7] = [
    "benchmark",
    "--frames",
    "2",
    "--width",
    "320",
    "--height",
    "180",
];

/// Reads `path` (keys joined by `.`) from `document`.
fn at<'a>(document: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(document, |value, key| &value[key])
}

/// Asserts the shape every `benchmark --json` report has on the small
/// workload, apart from the MP4 and GPU parts, and returns the report.
fn small_benchmark_report(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(output), "");
    let report = json_stdout(output);
    // The test reads JSON into a sorted map, so the keys come sorted.
    let keys: Vec<&str> = report
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "backend",
            "encoding",
            "evaluation",
            "gpu",
            "incremental_edit",
            "initialization",
            "peak_rss_bytes",
            "render",
            "time_to_first_frame_ms",
            "workload",
        ]
    );
    assert_eq!(
        report["workload"],
        json!({
            "project": "flagship",
            "composition": "flagship",
            "width": 320,
            "height": 180,
            "frame_rate": "30",
            "frames": 2,
            "edit_samples": 20,
        })
    );
    assert_eq!(
        report["backend"],
        json!({ "name": "vello_cpu", "kind": "cpu" })
    );
    assert_eq!(report["initialization"]["samples"], 1);
    for path in [
        "initialization.load_validate_ms",
        "initialization.total_ms",
        "time_to_first_frame_ms",
        "evaluation.mean_ms",
        "render.mean_ms",
        "render.frames_per_second",
        "encoding.png.mean_ms",
        "incremental_edit.mean_ms",
        "incremental_edit.apply_ms",
        "incremental_edit.evaluate_ms",
        "incremental_edit.render_ms",
    ] {
        let value = at(&report, path)
            .as_f64()
            .unwrap_or_else(|| panic!("{path}"));
        assert!(value > 0.0, "{path} = {value}");
    }
    for path in ["initialization.backend_ms", "initialization.assets_ms"] {
        assert!(at(&report, path).as_f64().unwrap() >= 0.0, "{path}");
    }
    for (phase, samples) in [
        ("evaluation", 2),
        ("render", 2),
        ("encoding.png", 2),
        ("incremental_edit", 20),
    ] {
        let timings = at(&report, phase);
        assert_eq!(timings["samples"], samples, "{phase}");
        let min = timings["min_ms"].as_f64().unwrap();
        let median = timings["median_ms"].as_f64().unwrap();
        let max = timings["max_ms"].as_f64().unwrap();
        assert!(
            min > 0.0 && min <= median && median <= max,
            "{phase}: {timings}"
        );
    }
    let fps = report["render"]["frames_per_second"].as_f64().unwrap();
    let mean = report["render"]["mean_ms"].as_f64().unwrap();
    assert!((fps - 1000.0 / mean).abs() < 1e-6 * fps, "{fps} {mean}");
    if cfg!(unix) {
        assert!(report["peak_rss_bytes"].as_u64().unwrap() > 1024 * 1024);
    }
    report
}

#[test]
fn benchmark_reports_every_phase_on_the_cpu_as_json() {
    let mut args = SMALL_BENCHMARK.to_vec();
    args.push("--json");
    let report = small_benchmark_report(&run(&args));
    assert_eq!(report["gpu"], json!({ "status": "not_requested" }));
    let mp4 = &report["encoding"]["mp4"];
    match mp4["status"].as_str().unwrap() {
        "measured" => {
            assert_eq!(mp4["frames"], 2, "{mp4}");
            let total = mp4["total_ms"].as_f64().unwrap();
            let render = mp4["render_ms"].as_f64().unwrap();
            let encode = mp4["encode_ms"].as_f64().unwrap();
            assert!(render > 0.0 && encode > 0.0, "{mp4}");
            assert!((total - (render + encode)).abs() < 1e-5, "{mp4}");
        }
        "skipped" => assert!(ffmpeg_on_path().is_none(), "{mp4}"),
        other => panic!("unexpected MP4 status {other}"),
    }
}

#[test]
fn benchmark_prints_every_phase_as_text() {
    let output = run(&SMALL_BENCHMARK);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    for line in [
        "workload: flagship (composition flagship), 320x180 at 30 fps, 2 frames, 20 edit samples\n",
        "backend: vello_cpu on the CPU\n",
        "initialization: ",
        "time to first frame: ",
        "evaluation: mean ",
        "render: mean ",
        "frames per second",
        "PNG encoding: mean ",
        "MP4 encoding: ",
        "incremental edit: mean ",
        "peak memory: ",
        "GPU: not requested\n",
    ] {
        assert!(text.contains(line), "{line:?} missing from {text}");
    }
}

#[test]
fn benchmark_without_ffmpeg_skips_the_mp4_measurement() {
    let dir = scratch("benchmark-no-ffmpeg");
    fs::create_dir_all(&dir).unwrap();
    let mut args = SMALL_BENCHMARK.to_vec();
    args.push("--json");
    let report = small_benchmark_report(&run_with_path(&args, dir.as_os_str()));
    let mp4 = report["encoding"]["mp4"].as_object().unwrap();
    assert_eq!(mp4.len(), 2, "{mp4:?}");
    assert_eq!(mp4["status"], "skipped");
    assert!(
        mp4["reason"].as_str().unwrap().contains("ffmpeg"),
        "{mp4:?}"
    );
    assert_eq!(report["gpu"], json!({ "status": "not_requested" }));
}

#[test]
fn help_lists_the_benchmark_command() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        stdout(&output)
            .lines()
            .any(|line| line.trim_start().starts_with("benchmark ")),
        "{output:?}"
    );
}

#[test]
fn benchmark_bad_arguments_are_usage_errors() {
    for args in [
        &["benchmark", "--frames", "0"][..],
        &["benchmark", "--frames", "1001"],
        &["benchmark", "--frames", "-1"],
        &["benchmark", "--frames", "many"],
        &["benchmark", "--width", "320"],
        &["benchmark", "--height", "180", "--json"],
        &["benchmark", "--backend", "auto"],
        &["benchmark", "--backend", "metal"],
        &["benchmark", "--width", "wide", "--height", "180"],
        &["benchmark", "flagship.eido"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
    }
}

#[test]
fn benchmark_refuses_an_oversized_canvas() {
    let args = [
        "benchmark",
        "--frames",
        "2",
        "--width",
        "8192",
        "--height",
        "8192",
        "--json",
    ];
    let errors = json_errors(&run(&args), false);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "limit_canvas_size");
    assert!(
        errors[0]["message"].as_str().unwrap().contains("8192x8192"),
        "{errors:?}"
    );

    let output = run(&args[..args.len() - 1]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).starts_with("error[limit_canvas_size] "),
        "{output:?}"
    );
}

/// Runs the binary with `args` without the CPU-only rule of [`run`], with an
/// empty `PATH`. Only tests of a build without the `gpu` feature use it, so
/// no GPU can be opened.
#[cfg(not(feature = "gpu"))]
fn run_without_gpu_feature(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env("PATH", "")
        .output()
        .unwrap()
}

#[cfg(not(feature = "gpu"))]
#[test]
fn doctor_reports_a_cpu_only_build() {
    let output = run_without_gpu_feature(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let report = json_stdout(&output);
    let gpu = report["gpu"].as_object().unwrap();
    assert_eq!(gpu.len(), 2, "{report}");
    assert_eq!(gpu["available"], false);
    assert!(
        gpu["reason"].as_str().unwrap().contains("feature"),
        "{report}"
    );
    let cpu = json!({ "name": "vello_cpu", "kind": "cpu" });
    assert_eq!(
        report,
        json!({
            "gpu": report["gpu"].clone(),
            "backends": { "selected": cpu, "cpu": cpu },
            "ffmpeg": { "available": false },
            "limits": { "max_dimension": 8192, "max_pixels": 16_777_216 },
        })
    );

    let output = run_without_gpu_feature(&["doctor"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    for fact in [
        "GPU: unavailable",
        "feature",
        "selected backend: vello_cpu on the CPU",
        "CPU backend: vello_cpu on the CPU",
        "FFmpeg: not found",
        "8192",
        "16777216",
    ] {
        assert!(text.contains(fact), "{fact:?} missing from {text}");
    }
}

#[cfg(not(feature = "gpu"))]
#[test]
fn auto_backend_falls_back_to_the_cpu_without_the_gpu_feature() {
    let dir = scratch("frame-auto");
    let project = small_project(&dir);
    let png = dir.join("auto.png");
    let png_arg = png.to_str().unwrap();
    let output = run_without_gpu_feature(&[
        "frame", &project, "--time", "1", "--output", png_arg, "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        json_stdout(&output)["backend"],
        json!({ "name": "vello_cpu", "kind": "cpu" })
    );
    let output = run_without_gpu_feature(&["frame", &project, "--time", "1", "--output", png_arg]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(stdout(&output).contains("on the CPU"), "{output:?}");
    assert!(!stdout(&output).contains("GPU"), "{output:?}");

    let sequence = dir.join("seq");
    let output = run_without_gpu_feature(&[
        "render",
        &project,
        "--frames",
        "0..2",
        "--output",
        sequence.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        json_stdout(&output)["backend"],
        json!({ "name": "vello_cpu", "kind": "cpu" })
    );
}

#[cfg(not(feature = "gpu"))]
#[test]
fn explicit_gpu_backend_is_unavailable_without_the_gpu_feature() {
    let dir = scratch("frame-gpu");
    let project = small_project(&dir);
    let png = dir.join("gpu.png");
    let sequence = dir.join("seq");
    for args in [
        &[
            "frame",
            &project,
            "--time",
            "1",
            "--backend",
            "gpu",
            "--output",
            png.to_str().unwrap(),
            "--json",
        ][..],
        &[
            "render",
            &project,
            "--frames",
            "0..2",
            "--backend",
            "gpu",
            "--output",
            sequence.to_str().unwrap(),
            "--json",
        ],
    ] {
        let output = run_without_gpu_feature(args);
        let errors = json_errors(&output, false);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0]["code"], "backend_unavailable");
        let message = errors[0]["message"].as_str().unwrap();
        assert!(message.contains("feature"), "{message}");
    }

    // An unknown backend is a usage error that lists the valid ones.
    let output = run_without_gpu_feature(&[
        "render",
        &project,
        "--backend",
        "metal",
        "--output",
        sequence.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("auto"), "{output:?}");
    assert_eq!(entry_names(&dir), ["project.eido"]);
}

#[cfg(not(feature = "gpu"))]
#[test]
fn benchmark_skips_the_gpu_sample_without_the_gpu_feature() {
    let mut args = SMALL_BENCHMARK.to_vec();
    args.extend_from_slice(&["--backend", "gpu", "--json"]);
    let report = small_benchmark_report(&run_without_gpu_feature(&args));
    let gpu = report["gpu"].as_object().unwrap();
    assert_eq!(gpu.len(), 2, "{gpu:?}");
    assert_eq!(gpu["status"], "skipped");
    assert!(
        gpu["reason"].as_str().unwrap().contains("feature"),
        "{gpu:?}"
    );
    // The empty PATH has no FFmpeg either.
    assert_eq!(report["encoding"]["mp4"]["status"], "skipped");

    let mut args = SMALL_BENCHMARK.to_vec();
    args.extend_from_slice(&["--backend", "gpu"]);
    let output = run_without_gpu_feature(&args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(stdout(&output).contains("GPU: skipped: "), "{output:?}");

    // An oversized GPU canvas is refused before anything runs.
    let output = run_without_gpu_feature(&[
        "benchmark",
        "--backend",
        "gpu",
        "--width",
        "8192",
        "--height",
        "8192",
        "--json",
    ]);
    let errors = json_errors(&output, false);
    assert_eq!(errors[0]["code"], "limit_canvas_size");
}

/// The sample edits file, `examples/flagship-edit.json`.
fn flagship_edit() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flagship-edit.json")
        .display()
        .to_string()
}

/// Creates `dir` and copies the flagship into it as `copy.eido`.
fn flagship_copy(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let copy = dir.join("copy.eido");
    fs::copy(flagship(), &copy).unwrap();
    copy
}

/// Writes `edits` as JSON to `dir/name`.
fn write_edits(dir: &Path, name: &str, edits: &Value) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, serde_json::to_string_pretty(edits).unwrap()).unwrap();
    path
}

/// The operation that updates the text of the flagship's `intro_title_1`.
fn update_intro_title(text: &str) -> Value {
    json!({ "op": "update_text", "node_id": "intro_title_1", "text": text })
}

/// Runs `patch <project> <edits>` with and without `--json`, asserts both
/// fail with the error code `code` and leave the directory of the project
/// byte for byte as it was, and returns the JSON errors.
fn assert_patch_fails(project: &Path, edits: &Path, code: &str) -> Vec<Value> {
    let dir = project.parent().unwrap();
    let names = entry_names(dir);
    let bytes = fs::read(project).unwrap();
    let project = project.to_str().unwrap();
    let edits = edits.to_str().unwrap();

    let output = run(&["patch", project, edits, "--json"]);
    let errors = json_errors(&output, false);
    assert_eq!(errors[0]["code"], code, "{errors:?}");
    assert_eq!(fs::read(project).unwrap(), bytes, "the project changed");
    assert_eq!(entry_names(dir), names, "a file was left behind");

    let output = run(&["patch", project, edits]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(stdout(&output), "");
    let lines: Vec<&str> = stderr(&output).lines().collect();
    assert_eq!(lines.len(), errors.len(), "{lines:?}");
    for (line, error) in lines.iter().zip(&errors) {
        let code = error["code"].as_str().unwrap();
        assert!(line.starts_with(&format!("error[{code}] ")), "{line}");
    }
    assert_eq!(fs::read(project).unwrap(), bytes, "the project changed");
    assert_eq!(entry_names(dir), names, "a file was left behind");
    errors
}

/// Runs `diff <before> <after> --json` and returns the changes.
fn diff_changes(before: &str, after: &str) -> Vec<Value> {
    let output = run(&["diff", before, after, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let document = json_stdout(&output);
    assert_eq!(document.as_object().unwrap().len(), 1, "{document}");
    document["changes"].as_array().unwrap().clone()
}

#[test]
fn patch_applies_the_sample_edit_to_a_flagship_copy() {
    // The end-to-end checks read this patched copy after the test has run.
    let dir = scratch("patch_flagship_sample");
    let copy = flagship_copy(&dir);
    let copy_path = copy.to_str().unwrap();
    let output = run(&["patch", copy_path, &flagship_edit(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let report = json_stdout(&output);
    assert_eq!(report.as_object().unwrap().len(), 3, "{report}");
    assert_eq!(report["file"], copy_path);
    assert_eq!(report["revision"], 1);
    assert_eq!(entry_names(&dir), ["copy.eido"], "a file was left behind");

    let changes = diff_changes(&flagship(), copy_path);
    assert_eq!(report["changes"], Value::Array(changes.clone()));
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_eq!(
        changes[0],
        json!({ "kind": "changed", "path": "/revision", "id": null, "before": 0, "after": 1 })
    );
    assert_eq!(changes[1]["kind"], "changed");
    assert_eq!(changes[1]["id"], "intro_title_1");
    assert!(
        changes[1]["path"]
            .as_str()
            .unwrap()
            .ends_with("/content/text"),
        "{changes:?}"
    );
    assert_eq!(changes[1]["before"], "Every frame,");
    assert_eq!(changes[1]["after"], "Every edit,");

    let text = fs::read_to_string(&copy).unwrap();
    let project = load_and_validate(&text).unwrap();
    assert_eq!(project.revision, 1);
    assert_eq!(
        to_canonical_string(&project).unwrap(),
        text,
        "not canonical"
    );

    let output = run(&["validate", copy_path, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(json_stdout(&output), json!({ "valid": true, "errors": [] }));
}

#[test]
fn patching_twice_raises_the_revision_twice() {
    let dir = scratch("patch-twice");
    let copy = flagship_copy(&dir);
    let copy_path = copy.to_str().unwrap();
    let first = write_edits(
        &dir,
        "first.json",
        &json!({ "base_revision": 0, "operations": [update_intro_title("Once,")] }),
    );
    let second = write_edits(
        &dir,
        "second.json",
        &json!({ "base_revision": 1, "operations": [update_intro_title("Twice,")] }),
    );
    for (edits, revision) in [(&first, 1), (&second, 2)] {
        let output = run(&["patch", copy_path, edits.to_str().unwrap(), "--json"]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(json_stdout(&output)["revision"], revision);
    }
    let project = load_and_validate(&fs::read_to_string(&copy).unwrap()).unwrap();
    assert_eq!(project.revision, 2);
    let changes = diff_changes(&flagship(), copy_path);
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_eq!(changes[0]["before"], 0);
    assert_eq!(changes[0]["after"], 2);
    assert_eq!(changes[1]["after"], "Twice,");
    assert_eq!(
        entry_names(&dir),
        ["copy.eido", "first.json", "second.json"]
    );
}

#[test]
fn patch_text_names_the_file_revision_and_changes() {
    let dir = scratch("patch-text");
    let copy = flagship_copy(&dir);
    let copy_path = copy.to_str().unwrap();
    let output = run(&["patch", copy_path, &flagship_edit()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(
        lines[0],
        format!("patched {copy_path} to revision 1, 2 changes")
    );
    assert_eq!(lines[1], "  changed /revision: 0 -> 1");
    assert!(lines[2].starts_with("  changed /compositions/"), "{text}");
    assert!(
        lines[2]
            .ends_with(r#"/content/text (id "intro_title_1"): "Every frame," -> "Every edit,""#),
        "{text}"
    );
}

#[test]
fn diff_of_a_file_against_itself_is_empty() {
    let file = flagship();
    assert_eq!(diff_changes(&file, &file), Vec::<Value>::new());
    let output = run(&["diff", &file, &file]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stdout(&output), "the projects are identical\n");
    assert_eq!(stderr(&output), "");
}

#[test]
fn diff_text_lists_one_line_per_change() {
    let dir = scratch("diff-text");
    let copy = flagship_copy(&dir);
    let copy_path = copy.to_str().unwrap();
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "operations": [
            update_intro_title("Every edit,"),
            { "op": "delete_node", "node_id": "intro_title_2" },
        ] }),
    );
    let output = run(&["patch", copy_path, edits.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    let changes = diff_changes(&flagship(), copy_path);
    let output = run(&["diff", &flagship(), copy_path]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), changes.len(), "{text}");
    assert_eq!(lines[0], "changed /revision: 0 -> 1");
    for (line, change) in lines.iter().zip(&changes) {
        let kind = change["kind"].as_str().unwrap();
        let path = change["path"].as_str().unwrap();
        assert!(line.starts_with(&format!("{kind} {path}")), "{line}");
        if let Some(id) = change["id"].as_str() {
            assert!(line.contains(&format!("(id {id:?})")), "{line}");
        }
    }
    assert!(
        lines.contains(
            &r#"removed /compositions/0/nodes/1/content/children/8 (id "intro_title_2")"#
        ),
        "{text}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.ends_with(r#""Every frame," -> "Every edit,""#)),
        "{text}"
    );
}

#[test]
fn diff_of_an_unloadable_file_is_an_error() {
    let missing = scratch("diff-missing").join("absent.eido");
    let missing = missing.to_str().unwrap();
    let invalid = fixture("invalid/duplicate_id.eido");
    let flagship = flagship();
    for (before, after, code) in [
        (missing, flagship.as_str(), "io_error"),
        (flagship.as_str(), missing, "io_error"),
        (invalid.as_str(), flagship.as_str(), "duplicate_id"),
    ] {
        let output = run(&["diff", before, after, "--json"]);
        let errors = json_errors(&output, false);
        assert_eq!(errors[0]["code"], code, "{errors:?}");

        let output = run(&["diff", before, after]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(stdout(&output), "");
        assert!(
            stderr(&output).starts_with(&format!("error[{code}] ")),
            "{output:?}"
        );
    }
}

/// The `stdout` of a successful run of `args`, which prints nothing on
/// stderr.
fn success(args: &[&str]) -> String {
    let output = run(args);
    assert_eq!(output.status.code(), Some(0), "{args:?}: {output:?}");
    assert_eq!(stderr(&output), "", "{args:?}");
    stdout(&output).to_owned()
}

#[test]
fn a_name_set_by_patch_shows_in_tree_inspect_and_diff() {
    let dir = scratch("name-set-by-patch");
    let copy = flagship_copy(&dir);
    let copy_path = copy.to_str().unwrap();
    let original = flagship();
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "operations": [
            { "op": "set_name", "node_id": "intro_title_1", "name": "Bar 1 fill" },
        ] }),
    );
    let output = run(&["patch", copy_path, edits.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(json_stdout(&output)["revision"], 1);

    // `tree` text: only the named node's line differs, with the name after
    // the id.
    let before = success(&["tree", &original]);
    let after = success(&["tree", copy_path]);
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();
    assert_eq!(before_lines.len(), after_lines.len());
    let differing: Vec<(&str, &str)> = before_lines
        .iter()
        .zip(&after_lines)
        .filter(|(before, after)| before != after)
        .map(|(before, after)| (*before, *after))
        .collect();
    assert_eq!(
        differing,
        [(
            "    text intro_title_1",
            r#"    text intro_title_1 "Bar 1 fill""#
        )]
    );

    // `tree --json`: a `name` key after the id, only on the named node.
    let tree = success(&["tree", copy_path, "--json"]);
    let compact: String = tree.split_whitespace().collect();
    assert!(
        compact.contains(r#""id":"intro_title_1","name":"Bar1fill","kind":"text""#),
        "{tree}"
    );
    assert_eq!(tree.matches("\"name\"").count(), 1, "{tree}");
    let tree: Value = serde_json::from_str(&tree).unwrap();
    let intro = &tree["compositions"][0]["nodes"][1];
    assert_eq!(intro["id"], "intro");
    assert!(intro.get("name").is_none(), "{intro}");
    assert_eq!(
        intro["children"][7],
        json!({ "id": "intro_title_1", "name": "Bar 1 fill", "kind": "text", "children": [] })
    );

    // `inspect` text and JSON.
    let before = success(&["inspect", &original]);
    let after = success(&["inspect", copy_path]);
    assert_eq!(
        after,
        before.replace("revision 0\n", "revision 1\n").replace(
            "\n  text intro_title_1\n",
            "\n  text intro_title_1 \"Bar 1 fill\"\n"
        )
    );
    let inspection: Value =
        serde_json::from_str(&success(&["inspect", copy_path, "--json"])).unwrap();
    let nodes = inspection["compositions"][0]["nodes"].as_array().unwrap();
    let named: Vec<&Value> = nodes
        .iter()
        .filter(|node| node.get("name").is_some())
        .collect();
    assert_eq!(
        named,
        [&json!({ "id": "intro_title_1", "name": "Bar 1 fill", "kind": "text" })]
    );

    // `inspect --time` text and JSON.
    let text = success(&["inspect", copy_path, "--time", "1"]);
    assert!(
        text.contains("\n    text intro_title_1 \"Bar 1 fill\": "),
        "{text}"
    );
    assert_eq!(
        text.matches("\"Bar 1 fill\"").count(),
        1,
        "only the named node shows a name: {text}"
    );
    let scene: Value =
        serde_json::from_str(&success(&["inspect", copy_path, "--time", "1", "--json"])).unwrap();
    assert_eq!(scene_node(&scene, "intro_title_1")["name"], "Bar 1 fill");
    assert!(scene_node(&scene, "intro_title_2").get("name").is_none());

    // `diff` lists the revision bump and the name.
    assert_eq!(
        diff_changes(&original, copy_path),
        [
            json!({ "kind": "changed", "path": "/revision", "id": null, "before": 0, "after": 1 }),
            json!({
                "kind": "changed",
                "path": "/compositions/0/nodes/1/content/children/7/name",
                "id": "intro_title_1",
                "before": null,
                "after": "Bar 1 fill",
            }),
        ]
    );
}

#[test]
fn a_name_is_written_as_a_quoted_string_before_the_rest_of_the_line() {
    let dir = scratch("name-placement");
    fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("copy.eido");
    fs::copy(fixture("valid/comprehensive.eido"), &copy).unwrap();
    let copy_path = copy.to_str().unwrap();
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "operations": [
            { "op": "set_name", "node_id": "intro_instance", "name": "Intro \"card\"" },
            { "op": "set_name", "node_id": "intro_title", "name": "Titre é" },
        ] }),
    );
    let output = run(&["patch", copy_path, edits.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    let tree = success(&["tree", copy_path]);
    assert!(
        tree.contains("\n  composition intro_instance \"Intro \\\"card\\\"\" -> intro\n"),
        "{tree}"
    );
    assert!(
        tree.ends_with("\n  text intro_title \"Titre é\"\n"),
        "{tree}"
    );

    let text = success(&["inspect", copy_path, "--time", "1.25"]);
    assert!(
        text.contains("\n  composition intro_instance \"Intro \\\"card\\\"\": "),
        "{text}"
    );
    assert!(
        text.contains("\n    text intro_title \"Titre é\" (in intro_instance): "),
        "{text}"
    );
}

#[test]
fn patch_with_an_empty_name_changes_nothing() {
    let dir = scratch("patch-empty-name");
    let copy = flagship_copy(&dir);
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "operations": [
            { "op": "set_name", "node_id": "intro_title_1", "name": "" },
        ] }),
    );
    let errors = assert_patch_fails(&copy, &edits, "invalid_name");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["path"], "/operations/0");
}

#[test]
fn validate_reports_a_null_or_empty_name_at_its_path() {
    let dir = scratch("validate-bad-name");
    fs::create_dir_all(&dir).unwrap();
    let (_, document) = comprehensive();
    for (name, code) in [
        (json!(null), "invalid_structure"),
        (json!(""), "invalid_name"),
    ] {
        let mut document = document.clone();
        document["compositions"][0]["nodes"][0]["name"] = name.clone();
        let file = dir.join("copy.eido");
        fs::write(&file, serde_json::to_string_pretty(&document).unwrap()).unwrap();
        let output = run(&["validate", file.to_str().unwrap(), "--json"]);
        let errors = json_errors(&output, true);
        assert_eq!(errors.len(), 1, "{name}: {errors:?}");
        assert_eq!(errors[0]["code"], code, "{name}");
        assert_eq!(errors[0]["path"], "/compositions/0/nodes/0/name", "{name}");
        assert_eq!(errors[0]["node_id"], "background", "{name}");
    }
}

#[test]
fn patch_with_an_unknown_node_id_changes_nothing() {
    let dir = scratch("patch-unknown-node");
    let copy = flagship_copy(&dir);
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "operations": [
            { "op": "update_text", "node_id": "no_such_node", "text": "Hello" },
        ] }),
    );
    let errors = assert_patch_fails(&copy, &edits, "unknown_node");
    assert_eq!(errors[0]["path"], "/operations/0");
}

#[test]
fn patch_with_a_bad_second_operation_changes_nothing() {
    let dir = scratch("patch-bad-second");
    let copy = flagship_copy(&dir);
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "operations": [
            update_intro_title("Every edit,"),
            { "op": "delete_node", "node_id": "no_such_node" },
        ] }),
    );
    let errors = assert_patch_fails(&copy, &edits, "unknown_node");
    assert_eq!(errors[0]["path"], "/operations/1");
}

#[test]
fn patch_against_another_revision_is_a_conflict() {
    let dir = scratch("patch-conflict");
    let copy = flagship_copy(&dir);
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "base_revision": 7, "operations": [update_intro_title("Every edit,")] }),
    );
    let errors = assert_patch_fails(&copy, &edits, "revision_conflict");
    assert_eq!(errors.len(), 1);

    // The same batch written against the project's revision applies.
    let edits = write_edits(
        &dir,
        "edits.json",
        &json!({ "base_revision": 0, "operations": [update_intro_title("Every edit,")] }),
    );
    let output = run(&[
        "patch",
        copy.to_str().unwrap(),
        edits.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(json_stdout(&output)["revision"], 1);
}

#[test]
fn patch_rejects_an_edits_file_that_is_not_an_edit_batch() {
    let dir = scratch("patch-not-a-batch");
    let copy = flagship_copy(&dir);
    let not_json = dir.join("not-json.json");
    fs::write(&not_json, "this is not JSON\n").unwrap();
    assert_patch_fails(&copy, &not_json, "invalid_json");

    let unknown = write_edits(
        &dir,
        "unknown-op.json",
        &json!({ "operations": [{ "op": "explode_node", "node_id": "intro_title_1" }] }),
    );
    let errors = assert_patch_fails(&copy, &unknown, "invalid_edit");
    assert!(
        errors[0]["path"]
            .as_str()
            .unwrap()
            .starts_with("/operations/0"),
        "{errors:?}"
    );

    // A project file is not an edit batch either.
    assert_patch_fails(&copy, Path::new(&flagship()), "invalid_edit");
}

#[test]
fn patch_with_a_missing_file_is_an_io_error() {
    let dir = scratch("patch-missing");
    let copy = flagship_copy(&dir);
    let missing_edits = dir.join("absent.json");
    let errors = assert_patch_fails(&copy, &missing_edits, "io_error");
    assert!(
        errors[0]["message"]
            .as_str()
            .unwrap()
            .contains(missing_edits.to_str().unwrap())
    );

    let missing_project = dir.join("absent.eido");
    let missing_project = missing_project.to_str().unwrap();
    let edits = flagship_edit();
    let output = run(&["patch", missing_project, &edits, "--json"]);
    let errors = json_errors(&output, false);
    assert_eq!(errors[0]["code"], "io_error");
    let output = run(&["patch", missing_project, &edits]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).starts_with("error[io_error] "),
        "{output:?}"
    );
    assert_eq!(entry_names(&dir), ["copy.eido"]);
}

#[test]
fn patch_rewrites_a_non_canonical_project_canonically() {
    let dir = scratch("patch-canonical");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("compact.eido");
    let original: Value = serde_json::from_str(&fs::read_to_string(flagship()).unwrap()).unwrap();
    let compact = serde_json::to_string(&original).unwrap();
    fs::write(&file, &compact).unwrap();

    let output = run(&["patch", file.to_str().unwrap(), &flagship_edit(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = fs::read_to_string(&file).unwrap();
    assert_ne!(text, compact);
    let project = load_and_validate(&text).unwrap();
    assert_eq!(project.revision, 1);
    assert_eq!(
        to_canonical_string(&project).unwrap(),
        text,
        "not canonical"
    );
    assert_eq!(entry_names(&dir), ["compact.eido"]);
}

#[test]
fn schema_edits_is_the_edit_batch_schema() {
    let output = run(&["schema", "--edits"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr(&output), "");
    assert_eq!(stdout(&output), edit_json_schema_string());
    let schema = json_stdout(&output);
    assert!(schema.get("$schema").is_some());
    assert_eq!(schema, edit_json_schema());
    assert_ne!(schema, json_schema());
    let text = stdout(&output);
    for name in [
        "create_node",
        "delete_node",
        "move_node",
        "set_property",
        "set_keyframe",
        "insert_keyframe",
        "remove_keyframe",
        "reorder_layer",
        "replace_asset",
        "update_text",
        "modify_time_range",
    ] {
        assert!(
            text.contains(&format!("\"{name}\"")),
            "the edit schema has no {name}"
        );
    }
}
