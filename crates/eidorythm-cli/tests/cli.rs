//! End-to-end tests of the `eidorythm` binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use eidorythm_scene::{json_schema, json_schema_string, load_str, to_canonical_string};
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

fn run(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().unwrap()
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
}
