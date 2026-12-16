use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn choice_survives_relaunch_and_never_switches_a_busy_request() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut start = Start::default();
    start.drafts.insert("w".into(), "still typing".into());
    start.sessions.insert("w".into(), "old".into());
    assert_eq!(Choice::load(&file, "/a").unwrap(), Choice::Claude);
    start.choose(&file, "w", "/a", Choice::Astra).unwrap();
    assert_eq!(Choice::load(&file, "/a").unwrap(), Choice::Astra);
    assert_eq!(Choice::load(&file, "/b").unwrap(), Choice::Claude);
    assert!(!start.sessions.contains_key("w"));
    start.asking = Some("w".into());
    start.choose(&file, "w", "/a", Choice::Opus).unwrap();
    assert_eq!(start.choice("w"), Choice::Astra);
    assert_eq!(start.drafts["w"], "still typing");
    assert_eq!(Choice::load(&file, "/a").unwrap(), Choice::Astra);
}

#[test]
fn named_models_only_add_the_requested_switch() {
    let base = talk_args("o/r", None);
    for (choice, model) in [
        (Choice::Claude, None),
        (Choice::Opus, Some("opus")),
        (Choice::Sonnet, Some("sonnet")),
        (Choice::Haiku, Some("haiku")),
    ] {
        let mut expected = base.clone();
        if let Some(model) = model {
            expected.extend(["--model".to_string(), model.into()]);
        }
        assert_eq!(choice.claude_args("o/r", None), expected);
    }
    assert_eq!(Choice::Codex.model(), None);
    assert_eq!(Choice::Astra.model(), Some("gpt-6.3-astra"));
}

#[test]
fn dispatch_previews_before_fixed_gh_calls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    let fake = |name: &str, body: &str| {
        let file = dir.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\nset -eu\n{body}")).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).unwrap();
    };
    fake(
        "codex",
        r#"test -z "$(/bin/ls -A)"
printf '%s\n' "$@" > "$PATH/args"
/bin/cat > "$PATH/input"
while [ "$#" -gt 0 ]; do
 case "$1" in
 --output-schema) /bin/cp "$2" "$PATH/schema";;
 -o) echo '{"message":"","actions":[{"kind":"create","number":0,"title":"--repo=other/x","body":"$(exit 1)"},{"kind":"create","number":0,"title":"Two","body":""}]}' > "$2";;
 esac
 shift
done"#,
    );
    fake(
        "gh",
        r#"echo "$GH_REPO $*" >> "$PATH/calls"
echo https://github.com/o/r/issues/3"#,
    );
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
    let (_, preview) = Choice::Astra
        .run(path, "o/r", None, "board", "split this", None)
        .unwrap();
    assert!(!dir.path().join("calls").exists());
    let args = read("args");
    assert!(args.starts_with(
        "exec\n--ignore-user-config\n--ephemeral\n--skip-git-repo-check\n-s\nread-only\n"
    ));
    assert!(args.contains("-m\ngpt-6.3-astra\n"));
    assert!(args.contains("features.shell_tool=false"));
    assert!(!args.contains("split this"));
    assert!(read("input").contains("split this"));
    let schema: serde_json::Value = serde_json::from_str(&read("schema")).unwrap();
    assert_eq!(
        schema["properties"]["actions"]["items"]["additionalProperties"],
        false
    );
    Choice::Astra
        .run(path, "o/r", None, "board", "split this", preview)
        .unwrap();
    assert_eq!(
        read("calls"),
        "o/r issue create --repo o/r --title=--repo=other/x --body=$(exit 1)\no/r issue create --repo o/r --title=Two --body=\n"
    );
    Choice::Codex
        .run(path, "o/r", None, "board", "draft", None)
        .unwrap();
    assert!(!read("args").lines().any(|a| a == "-m"));
    fake("codex", "exit 1");
    fake(
        "claude",
        r#"echo '{"is_error":false,"subtype":"success","result":"ok"}'"#,
    );
    assert!(
        Choice::Astra
            .run(path, "o/r", None, "", "draft", None)
            .is_err()
    );
    assert_eq!(
        parse_talk(
            &cli::claude(
                path,
                path,
                "o/r",
                &Choice::Opus.claude_args("o/r", None),
                "draft"
            )
            .unwrap()
        )
        .unwrap()
        .says,
        "ok"
    );
}

#[test]
fn existing_tickets_are_checked_before_writes_and_foreign_targets_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    for (name, script) in [
        (
            "gh",
            r#"test "$GH_HOST/$GH_REPO" = "github.com/o/r"
if [ "$2" = view ]; then
  echo '{"url":"https://github.com/o/r/issues/61","title":"One","body":"Original text"}'
else
  echo "$*" >> "$PATH/changes"
fi"#,
        ),
        (
            "codex",
            r#"while [ "$1" != -o ]; do shift; done
/usr/bin/grep -q 'Original text' || exit 1
echo '{"message":"","actions":[
{"kind":"edit","number":61,"title":"Updated","body":""},
{"kind":"comment","number":61,"title":"","body":"Comment"},
{"kind":"close","number":61,"title":"","body":""},
{"kind":"reopen","number":61,"title":"","body":""}]}' > "$2""#,
        ),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}")).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let run = |repo, preview| Choice::Codex.run(path, repo, None, "", "update #61", preview);
    let (_, preview) = run("o/r", None).unwrap();
    assert!(run("o/other", preview).is_err());
    let (_, preview) = run("o/r", None).unwrap();
    let changes = dir.path().join("changes");
    assert!(!changes.exists());
    run("o/r", preview).unwrap();
    assert_eq!(
        std::fs::read_to_string(&changes).unwrap(),
        "issue edit --repo o/r 61 --title=Updated\nissue comment --repo o/r 61 --body=Comment\nissue close --repo o/r 61\nissue reopen --repo o/r 61\n"
    );
    std::fs::write(
        dir.path().join("gh"),
        "#!/bin/sh\necho '{\"url\":\"https://github.com/o/r/pull/61\",\"title\":\"One\",\"body\":\"\"}'",
    )
    .unwrap();
    assert!(run("o/r", None).is_err());
}

#[test]
fn invalid_preferences_block_the_affected_project_until_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut start = Start::default();
    start.choose(&file, "a", "/a", Choice::Codex).unwrap();
    assert!(Choice::load(dir.path(), "/a").is_err());
    for bad in [
        "{",
        "[]",
        r#"{"ticketModels":null}"#,
        r#"{"ticketModels":42}"#,
        r#"{"ticketModels":{"/a":null}}"#,
        r#"{"ticketModels":{"/a":{"claude":null}}}"#,
        r#"{"ticketModels":{"/a":"unknown"}}"#,
    ] {
        std::fs::write(&file, bad).unwrap();
        assert!(start.load_model(&file, "a", "/a").is_err());
        assert_eq!(start.choice("a"), Choice::Codex);
        assert!(start.checked_model(&file, "a", "/a").is_err());
    }
    std::fs::write(&file, r#"{"ticketModels":{"/a":"unknown","/b":"codex"}}"#).unwrap();
    start.load_model(&file, "b", "/b").unwrap();
    assert_eq!(start.checked_model(&file, "b", "/b"), Ok(Choice::Codex));
    start.choose(&file, "a", "/a", Choice::Codex).unwrap();
    assert_eq!(start.checked_model(&file, "a", "/a"), Ok(Choice::Codex));
    std::fs::write(&file, "{").unwrap();
    assert!(start.choose(&file, "b", "/b", Choice::Claude).is_err());
    assert!(start.checked_model(&file, "b", "/b").is_err());
    std::fs::write(&file, r#"{"ticketModels":{"/b":"bad"}}"#).unwrap();
    start.choose(&file, "b", "/b", Choice::Claude).unwrap();
    assert_eq!(start.checked_model(&file, "b", "/b"), Ok(Choice::Claude));
}

#[test]
fn edits_require_planning_input_and_check_every_replacement_before_creating() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    for (name, script) in [
        (
            "gh",
            r#"if [ "$2" = view ]; then
  /bin/cat "$PATH/current"
else
  echo "$*" >> "$PATH/writes"
fi"#,
        ),
        (
            "codex",
            r#"while [ "$1" != -o ]; do shift; done
/bin/cp "$PATH/plan" "$2""#,
        ),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}")).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let current = |title: &str, body: &str| {
        std::fs::write(
            dir.path().join("current"),
            serde_json::json!({"url":"https://github.com/o/r/issues/61","title":title,"body":body})
                .to_string(),
        )
        .unwrap()
    };
    let run = |text: &str, preview| Choice::Codex.run(path, "o/r", None, "#61 One", text, preview);
    for (title, body) in [("New", ""), ("", "Original plus criteria")] {
        std::fs::write(
            dir.path().join("plan"),
            serde_json::json!({"message":"","actions":[
                {"kind":"create","number":0,"title":"First","body":""},
                {"kind":"edit","number":61,"title":title,"body":body}
            ]})
            .to_string(),
        )
        .unwrap();
        assert!(run("update One", None).err().unwrap().contains("#61"));
        current("One", "Original");
        let (_, preview) = run("update #61", None).unwrap();
        current(
            if title.is_empty() { "One" } else { "Changed" },
            if body.is_empty() {
                "Original"
            } else {
                "Changed"
            },
        );
        assert!(run("update #61", preview).is_err());
        assert!(!dir.path().join("writes").exists());
    }
    std::fs::write(
        dir.path().join("current"),
        r#"{"url":"https://github.com/o/r/issues/61","title":"One"}"#,
    )
    .unwrap();
    assert!(run("update #61", None).is_err());
    current("One", "Original");
    let (_, preview) = run("update #61", None).unwrap();
    current("Renamed", "Original");
    run("update #61", preview).unwrap();
    assert!(dir.path().join("writes").exists());
}
