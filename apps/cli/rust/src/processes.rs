//! `blockodile processes`: a project's guidance in `.blockodile/`, and pull requests that change it.

use crate::js::{self, re};
use crate::json::{Shape, parse_json, pretty, str_of, stringify};
use crate::project::{PROCESSES, config, process_path};
use crate::readiness::{Evidence, git, repository_top, setup_evidence};
use crate::run::{ask, err, hex, out, random_name, sha256};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

const LIBRARIES: [&str; 2] = ["skills", "automations"];
const LIMIT: usize = 8000;
const LEGACY: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "CONTRIBUTING.md"];
const WIKI: &str = ".blockodile/wiki";

/// A path in `.blockodile/` and its text, in the order they are listed.
type Templates = Vec<(String, String)>;

fn defaults() -> Templates {
    let settings = json!({
        "review": {"enabled": true},
        "wiki": {"enabled": true, "updateOnPullRequest": true},
        "pullRequest": {"requireHumanMerge": true},
    });
    let mut all = vec![
        (
            "instructions.md".into(),
            "# Project instructions\n\nRead the relevant processes before starting work. Keep changes scoped to the ticket and document how to verify them.\n".into(),
        ),
        ("config.json".into(), pretty(&settings)),
    ];
    all.extend(PROCESSES.map(|(name, text)| {
        let title = name.replacen('-', " ", 1);
        (process_path(name), format!("# {title}\n\n{text}\n"))
    }));
    all
}

fn text_in<'t>(all: &'t mut Templates, path: &str) -> &'t mut String {
    let at = all.iter().position(|(p, _)| p == path);
    let at = at.unwrap_or_else(|| {
        all.push((path.into(), String::new()));
        all.len() - 1
    });
    &mut all[at].1
}

fn is_template(path: &str) -> bool {
    re!(r"^(skills|automations)\/[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}\.md$").test(path)
}

fn lstat(path: &Path) -> Option<Metadata> {
    fs::symlink_metadata(path).ok()
}

fn at<E: std::fmt::Display>(path: &Path) -> impl FnOnce(E) -> String {
    let path = path.display().to_string();
    move |e| format!("{path}: {e}")
}

fn catalog(folder: &Path) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    for library in LIBRARIES {
        let dir = folder.join(library);
        if lstat(&dir).is_none() {
            continue;
        }
        let mut names: Vec<String> = fs::read_dir(&dir)
            .map_err(at(&dir))?
            .flatten()
            .map(|e| format!("{library}/{}", e.file_name().to_string_lossy()))
            .filter(|p| is_template(p))
            .collect();
        names.sort();
        paths.extend(names);
        if paths.len() > 100 {
            return Err(
                "More than 100 project templates. Keep the active files in skills and automations."
                    .into(),
            );
        }
    }
    Ok(paths)
}

/// None: no such file.
fn read(root: &Path, file: &str) -> Result<Option<String>> {
    let full = root.join(file);
    let Some(stat) = lstat(&full) else {
        return Ok(None);
    };
    if !stat.is_file() || stat.len() > 65536 {
        return Err(format!("{file} must be a regular file of at most 64 KiB"));
    }
    let bytes = fs::read(&full).map_err(at(&full))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{file} is not UTF-8 text"))?;
    Ok(Some(text.strip_prefix('\u{feff}').unwrap_or(&text).into()))
}

fn check(root: &Path) -> Result<()> {
    let names = ["", "/processes", "/skills", "/automations"].map(|n| format!(".blockodile{n}"));
    match names
        .iter()
        .find(|n| lstat(&root.join(n)).is_some_and(|m| !m.is_dir()))
    {
        Some(name) => Err(format!("{name} must be a directory, not a link")),
        None => Ok(()),
    }
}

fn validate(file: &str, text: &str) -> Result<()> {
    if js::trim(text).is_empty() || text.len() > LIMIT {
        return Err(format!("{file} needs 1–8000 bytes of text"));
    }
    if file == "config.json" {
        let settings = parse_json(text).ok_or_else(|| format!("{file} is not valid JSON"))?;
        config()
            .read(&settings)
            .map_err(|why| format!("{file}: {why}"))?;
    }
    Ok(())
}

/// `file`'s guidance: none when it is empty, isn't there, or is only a link to the other name, which is
/// imported on its own turn. Never read through a link.
fn guidance(root: &Path, file: &'static str) -> Result<Option<(&'static str, String)>> {
    let peer = match file {
        "AGENTS.md" => Some("CLAUDE.md"),
        "CLAUDE.md" => Some("AGENTS.md"),
        _ => None,
    };
    if let Some(peer) = peer
        && let Ok(target) = fs::read_link(root.join(file))
        && target
            .to_str()
            .is_some_and(|t| t.strip_prefix("./").unwrap_or(t) == peer)
        && lstat(&root.join(peer)).is_some_and(|m| m.is_file())
    {
        return Ok(None);
    }
    let text = read(root, file)?.unwrap_or_default();
    let text = js::trim(&text);
    Ok((!text.is_empty()).then(|| (file, text.into())))
}

fn instructions(imported: &[(&str, String)]) -> String {
    let sections: Vec<String> = imported
        .iter()
        .map(|(file, text)| format!("## From {file}\n\n{text}"))
        .collect();
    format!("# Project instructions\n\n{}\n", sections.join("\n\n"))
}

fn write_new(path: &Path, text: &str) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(at(path))
}

/// Each file with its text (none: missing). `init` and `import` first write the ones that are missing.
fn inspect(dir: &str, action: &str) -> Result<Vec<(String, Option<String>)>> {
    let root = repository_top(dir)?;
    let root = Path::new(&root);
    check(root)?;
    let folder = root.join(".blockodile");
    let list = || -> Result<Vec<(String, Option<String>)>> {
        let own = defaults().into_iter().map(|(path, _)| path);
        own.chain(catalog(&folder)?)
            .map(|path| Ok((path.clone(), read(&folder, &path)?)))
            .collect()
    };
    let files = list()?;
    if !matches!(action, "init" | "import") {
        return Ok(files);
    }
    let is_missing = |path: &str| files.iter().any(|(p, text)| p == path && text.is_none());
    let mut templates = defaults();
    if let Some(old) = read(&folder, "review.md")?.filter(|t| !js::trim(t).is_empty()) {
        *text_in(&mut templates, "processes/review.md") = old;
    }
    if action == "import" {
        if !is_missing("instructions.md") {
            return Err("Existing instructions.md preserved. Edit it to add more guidance.".into());
        }
        let mut imported = Vec::new();
        for file in LEGACY {
            imported.extend(guidance(root, file)?);
        }
        if imported.is_empty() {
            return Err(
                "No AGENTS.md, CLAUDE.md or CONTRIBUTING.md to import. Choose Set up instead."
                    .into(),
            );
        }
        *text_in(&mut templates, "instructions.md") = instructions(&imported);
    }
    templates.retain(|(path, _)| is_missing(path));
    for (path, text) in &templates {
        validate(path, text)?;
    }
    for name in ["processes", "skills", "automations"] {
        let dir = folder.join(name);
        fs::create_dir_all(&dir).map_err(at(&dir))?;
    }
    for (path, text) in &templates {
        write_new(&folder.join(path), text)?;
    }
    list()
}

// ---- pull requests ----

// Publish only the previewed text. No checkout, staging, changing the user's branch or executing repo
// hooks.
fn github(endpoint: &str, body: Option<&Value>) -> Result<Value> {
    let mut gh = Command::new("gh");
    gh.args(["api", "--hostname", "github.com", endpoint]);
    if body.is_some() {
        gh.args(["--method", "POST", "--input", "-"]);
    }
    let input = body.map(stringify).unwrap_or_default();
    let said = ask(
        &mut gh,
        input.as_bytes(),
        Duration::from_secs(30),
        crate::run::MOST,
    )
    .map_err(|e| format!("gh: {e}"))?;
    if !said.ok() {
        let why = said.error();
        let why = js::trim(&why);
        return Err(if why.is_empty() {
            "GitHub request failed".into()
        } else {
            why.into()
        });
    }
    parse_json(&said.text()).ok_or_else(|| "GitHub's answer is not JSON".into())
}

/// The text at `path` (`object.sha`) of what GitHub answered.
fn field(answer: &Value, path: &str) -> Result<String> {
    path.split('.')
        .try_fold(answer, |v, key| v.get(key))
        .and_then(Value::as_str)
        .map(Into::into)
        .ok_or_else(|| format!("GitHub's answer has no {path}"))
}

fn list(answer: &Value) -> Result<&Vec<Value>> {
    let list = answer.as_array();
    list.ok_or_else(|| "GitHub's answer is not a list".into())
}

struct Change {
    path: String,
    /// None: it must not be there yet.
    before: Option<String>,
    after: String,
}

fn propose(repo: &str, file: &str, before: Option<&str>, after: &str) -> Result<String> {
    let known = defaults().iter().any(|(path, _)| path == file) || is_template(file);
    if !known || !re!(r"^[-A-Za-z0-9_.]+\/[-A-Za-z0-9_.]+$").test(repo) {
        return Err("Unknown project or process".into());
    }
    validate(file, after)?;
    if before == Some(after) {
        return Err("No changes to propose".into());
    }
    let path = format!(".blockodile/{file}");
    let title = format!("Update {path}");
    let change = Change {
        path,
        before: before.map(Into::into),
        after: after.into(),
    };
    publish(repo, &[change], &title, None)
}

/// The git object id of a file with this text.
fn blob_id(text: &str) -> String {
    hex(&Sha1::digest(format!("blob {}\0{text}", text.len())))
}

/// `guards` makes it a setup: files that must still match, and one open setup PR at a time.
fn publish(
    repo: &str,
    changes: &[Change],
    title: &str,
    guards: Option<&[(&str, Option<String>)]>,
) -> Result<String> {
    let root = format!("repos/{repo}");
    let get = |path: &str| github(&format!("{root}{path}"), None);
    let post = |path: &str, body: &Value| github(&format!("{root}{path}"), Some(body));
    let setups = match guards {
        Some(_) => get("/git/matching-refs/heads/blockodile/setup-?per_page=100")?,
        None => json!([]),
    };
    let setups = list(&setups)?;
    for setup in setups {
        let branch = field(setup, "ref")?.replacen("refs/heads/", "", 1);
        let owner = repo.split('/').next().unwrap_or_default();
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("state", "open")
            .append_pair("head", &format!("{owner}:{branch}"))
            .finish();
        if let Some(open) = list(&get(&format!("/pulls?{query}"))?)?.first() {
            return Err(format!(
                "A setup PR is already open. Merge or close it first · {}",
                field(open, "html_url")?
            ));
        }
    }
    let base = field(&get("")?, "default_branch")?;
    let branch: Vec<String> = base.split('/').map(js::encode_uri_component).collect();
    let tip = field(
        &get(&format!("/git/ref/heads/{}", branch.join("/")))?,
        "object.sha",
    )?;
    let head = get(&format!("/git/commits/{tip}"))?;
    let (head_sha, head_tree) = (field(&head, "sha")?, field(&head, "tree.sha")?);

    let mut trees: HashMap<String, Value> = HashMap::new();
    let expected = changes
        .iter()
        .map(|c| (c.path.as_str(), &c.before))
        .chain(guards.unwrap_or_default().iter().map(|(p, b)| (*p, b)));
    for (path, before) in expected {
        let mut current = Some(head_tree.clone());
        let parts: Vec<&str> = path.split('/').collect();
        for (i, name) in parts.iter().enumerate() {
            let Some(sha) = current.take() else { break };
            if !trees.contains_key(&sha) {
                let tree = get(&format!("/git/trees/{sha}"))?;
                if tree.get("truncated") != Some(&Value::Bool(false)) {
                    return Err(format!("GitHub lists only part of the folder of {path}"));
                }
                trees.insert(sha.clone(), tree);
            }
            let entries = trees[&sha].get("tree").unwrap_or(&Value::Null);
            let Some(entry) = list(entries)?.iter().find(|e| str_of(e, "path") == *name) else {
                break;
            };
            let mode = if i + 1 == parts.len() {
                "100644"
            } else {
                "040000"
            };
            if str_of(entry, "mode") != mode {
                return Err(format!("Unsupported file type in {path}"));
            }
            current = Some(field(entry, "sha")?);
        }
        if current != before.as_deref().map(blob_id) {
            return Err(format!(
                "Default branch differs from the preview at {path}. Commit or sync it, then reload."
            ));
        }
    }

    let tree: Vec<Value> = changes
        .iter()
        .map(|c| json!({"path": c.path, "mode": "100644", "type": "blob", "content": c.after}))
        .collect();
    let next = post("/git/trees", &json!({"base_tree": head_tree, "tree": tree}))?;
    let next = field(&next, "sha")?;
    let name = if guards.is_some() {
        let changes: Vec<Value> = changes
            .iter()
            .map(|c| json!({"path": c.path, "before": c.before, "after": c.after}))
            .collect();
        format!("setup-{}", &digest(&json!([head_sha, changes]))[..16])
    } else {
        let random = random_name().map_err(|e| e.to_string())?;
        format!("process-{}", &random[..12])
    };
    let branch = format!("blockodile/{name}");
    let full = format!("refs/heads/{branch}");
    // Left by a try whose PR failed to open or was closed: reuse it only as it was.
    if let Some(left) = setups.iter().find(|s| str_of(s, "ref") == full) {
        let commit = get(&format!("/git/commits/{}", field(left, "object.sha")?))?;
        if field(&commit, "tree.sha")? != next {
            return Err(format!(
                "Branch {branch} was changed. Delete it to set up again."
            ));
        }
    } else {
        let commit = post(
            "/git/commits",
            &json!({"message": title, "tree": next, "parents": [head_sha]}),
        )?;
        let sha = field(&commit, "sha")?;
        post("/git/refs", &json!({"ref": full, "sha": sha}))?;
    }
    post(
        "/pulls",
        &json!({
            "title": title,
            "head": branch,
            "base": base,
            "draft": true,
            "body": "Review the proposed project changes before merging. Existing rules apply to this PR.",
        }),
    )
    .and_then(|pr| field(&pr, "html_url"))
    .map_err(|why| format!("Check branch {branch} before retrying. Error: {why}"))
}

// ---- setting a project up ----

fn digest(value: &Value) -> String {
    sha256(stringify(value))
}

struct Plan {
    sources: Vec<String>,
    files: Templates,
    version: String,
}

fn setup_preview(dir: &str, wiki: &str) -> Result<Plan> {
    let top = repository_top(dir)?;
    let root = Path::new(&top);
    check(root)?;
    let folder = root.join(".blockodile");
    let Evidence {
        mut sources,
        files: listed,
        docs,
        commands,
    } = setup_evidence(&top)?;
    let mut templates = defaults();
    let present = |path: &str| lstat(&folder.join(path)).is_some();
    let is_listed = |file: &str| listed.iter().any(|f| f == file);
    // A file Git ignores is private, and one that can't be copied must not stop the rest.
    let why_not =
        |file: &str| (!is_listed(file)).then(|| format!("{file} is not in the files Git lists"));
    let uncopied = |file: &str| is_listed(file) && root.join(file).exists();
    if !present("instructions.md") {
        let mut imported = Vec::new();
        let mut linked = Vec::new();
        for file in LEGACY {
            if lstat(&root.join(file)).is_none() {
                continue;
            }
            match why_not(file).map_or_else(|| guidance(root, file), Err) {
                Ok(found) => imported.extend(found),
                Err(why) => {
                    sources.push(format!("Not imported · {why}"));
                    if uncopied(file) {
                        linked.push(file);
                    }
                }
            }
        }
        sources.extend(imported.iter().map(|(f, _)| format!("Guidance · {f}")));
        let text = instructions(&imported);
        let own = text_in(&mut templates, "instructions.md");
        if !linked.is_empty() || text.len() > LIMIT {
            let files: Vec<&str> = imported.iter().map(|(f, _)| *f).chain(linked).collect();
            *own += &format!("\nRead the repository guidance in {}.\n", files.join(", "));
        } else if !imported.is_empty() {
            *own = text;
        }
    }
    if !present("processes/review.md") && present("review.md") {
        let file = ".blockodile/review.md";
        let old = why_not(file).map_or_else(|| read(root, file), Err);
        let text = match old {
            Ok(old) => old.filter(|t| !js::trim(t).is_empty()),
            Err(why) => {
                sources.push(format!("Not imported · {why}"));
                uncopied(file).then(String::new)
            }
        };
        if let Some(text) = text {
            sources.push(format!("Review guidance · {file}"));
            *text_in(&mut templates, "processes/review.md") =
                if text.is_empty() || text.len() > LIMIT {
                    format!("# Review\n\nFollow {file}.\n")
                } else {
                    text
                };
        }
    }
    if !commands.is_empty() {
        let checks: Vec<Value> = commands
            .iter()
            .map(|(command, install)| {
                let tool = command.split(' ').next().unwrap_or_default();
                let end = if command == "make check" {
                    "-check"
                } else {
                    "-test"
                };
                // QA runs in a fresh checkout, without dependencies.
                let run = install
                    .as_ref()
                    .map_or_else(|| command.clone(), |i| format!("{i} && {command}"));
                json!({
                    "name": format!("{tool}{end}"),
                    "run": run,
                    "needs": [tool],
                    "required": false,
                    "timeoutMinutes": 20,
                })
            })
            .collect();
        *text_in(&mut templates, "qa.json") = pretty(&json!({"checks": checks}));
        let commands: Vec<String> = commands.iter().map(|(c, _)| format!("- `{c}`")).collect();
        *text_in(&mut templates, "processes/testing.md") +=
            &format!("\nProject checks\n\n{}\n", commands.join("\n"));
    }
    let settings = if wiki == WIKI {
        read(&folder, "config.json")?
    } else {
        None
    };
    let disabled = match settings.as_deref().filter(|s| !s.is_empty()) {
        None => false,
        Some(text) => {
            let read = parse_json(text)
                .ok_or("Fix .blockodile/config.json, then reload. It is not valid JSON.")?;
            read.pointer("/wiki/enabled") == Some(&Value::Bool(false))
        }
    };
    let other = listed.iter().find(|f| {
        !present("wiki")
            && !f.starts_with(".blockodile/")
            && js::basename(f) == "index.md"
            && is_listed(&js::join([js::dirname(f), "log.md"]))
    });
    if wiki != WIKI {
        sources.push(format!("Keeping custom Wiki · {wiki}"));
    } else if disabled {
        sources.push("Wiki disabled · .blockodile/config.json".into());
    } else if let Some(other) = other {
        sources.push(format!(
            "Existing Wiki · {} · Set wikiDirByRepo to use it",
            js::dirname(other)
        ));
    } else {
        if lstat(&folder.join("wiki")).is_some_and(|m| !m.is_dir()) {
            return Err("Expected a Wiki directory, not a link".into());
        }
        let docs: Vec<String> = docs.iter().map(|f| format!("- [{f}](../../{f})")).collect();
        let docs = if docs.is_empty() {
            "Add project documentation here.".into()
        } else {
            docs.join("\n")
        };
        *text_in(&mut templates, "wiki/index.md") = format!("# Project Wiki\n\n{docs}\n");
        *text_in(&mut templates, "wiki/log.md") =
            "# Wiki log\n\n- Initialized project Wiki.\n".into();
    }
    let mut files = Vec::new();
    for (path, after) in templates {
        if present(&path) {
            sources.push(format!("Keeping .blockodile/{path}"));
            continue;
        }
        validate(&path, &after)?;
        files.push((path, after));
    }
    let version = digest(&json!({
        "root": top,
        "wiki": wiki,
        "files": listing(&files),
        "settings": settings,
    }));
    Ok(Plan {
        sources,
        files,
        version,
    })
}

fn listing(files: &Templates) -> Vec<Value> {
    files
        .iter()
        .map(|(path, after)| json!({"path": path, "after": after}))
        .collect()
}

/// `request`: what `selection` lets through.
fn propose_setup(dir: &str, request: &Value) -> Result<String> {
    let wiki = request.get("wiki").and_then(Value::as_str).unwrap_or(WIKI);
    let plan = setup_preview(dir, wiki)?;
    let paths = crate::json::array_of(request, "paths");
    let selected: Vec<Change> = plan
        .files
        .into_iter()
        .filter(|(path, _)| paths.iter().any(|p| p == path))
        .map(|(path, after)| Change {
            path: format!(".blockodile/{path}"),
            before: None,
            after,
        })
        .collect();
    if selected.is_empty()
        || plan.version != str_of(request, "version")
        || selected.len() != paths.len()
    {
        return Err("Setup changed. Reload the preview.".into());
    }
    let mut guards = Vec::new();
    if selected
        .iter()
        .any(|c| c.path.starts_with(".blockodile/wiki/"))
    {
        let settings = ".blockodile/config.json";
        let root = repository_top(dir)?;
        guards.push((settings, read(Path::new(&root), settings)?));
    }
    let repo = str_of(request, "repo");
    publish(repo, &selected, "Set up Blockodile", Some(&guards))
}

/// The repository of `dir`'s origin, when it is `expected`.
fn verify_origin(dir: &str, expected: &str) -> Result<String> {
    let origin = git(dir, &["remote", "get-url", "origin"]).map_err(|e| e.message)?;
    re!(
        r"^(?:git@github\.com:|https:\/\/github\.com\/|ssh:\/\/git@github\.com\/)([\w.-]+\/[\w.-]+?)(?:\.git)?$"
    )
    .exec(js::trim(&origin))
    .map(|m| m.text(1).to_string())
    .filter(|repo| js::lower(repo) == js::lower(expected))
    .ok_or_else(|| "Expected a matching github.com origin".into())
}

fn selection() -> Shape {
    let repo = |s: &str| re!(r"^[\w-]+\/[\w-][\w.-]*$").test(s);
    Shape::Fields(vec![
        ("repo", true, Shape::Like(repo, "owner/repo")),
        ("wiki", false, Shape::Text),
        ("version", true, Shape::Text),
        (
            "paths",
            true,
            Shape::List(Box::new(Shape::Text), 1, usize::MAX),
        ),
    ])
}

fn run(args: &[String]) -> Result<String> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let (action, dir) = (arg(0).unwrap_or("show"), arg(1).unwrap_or("."));
    if matches!(action, "preview" | "setup") {
        let request = parse_json(arg(2).unwrap_or("{}")).ok_or("The request is not valid JSON")?;
        if action == "setup" {
            let request = selection().read(&request)?;
            verify_origin(dir, str_of(&request, "repo"))?;
            return propose_setup(dir, &request).map(|url| stringify(&url.into()));
        }
        let input = Shape::Fields(vec![("wiki", false, Shape::Text)]).read(&request)?;
        let wiki = input.get("wiki").and_then(Value::as_str).unwrap_or(WIKI);
        let plan = setup_preview(dir, wiki)?;
        return Ok(stringify(&json!({
            "sources": plan.sources,
            "files": listing(&plan.files),
            "version": plan.version,
        })));
    }
    if args.len() > 2 || !["show", "init", "import", "propose"].contains(&action) {
        return Err(
            "usage: blockodile processes [show|init|import|propose|preview|setup] [folder]".into(),
        );
    }
    let files = inspect(dir, action)?;
    if action == "propose" {
        let mut input = String::new();
        std::io::stdin()
            .read_to_string(&mut input)
            .map_err(|e| e.to_string())?;
        let input = parse_json(&input).ok_or("The request is not valid JSON")?;
        let input = Shape::Fields(vec![
            ("path", true, Shape::Text),
            ("before", true, Shape::Text.or_null()),
            ("after", true, Shape::Text),
            ("repo", true, Shape::Text),
        ])
        .read(&input)?;
        let repo = verify_origin(dir, str_of(&input, "repo"))?;
        let path = str_of(&input, "path");
        let before = input.get("before").and_then(Value::as_str);
        let now = files.iter().find(|(p, _)| p == path);
        if now.is_none_or(|(_, text)| text.as_deref() != before) {
            return Err("File changed. Reload before proposing.".into());
        }
        return propose(&repo, path, before, str_of(&input, "after"));
    }
    let files: Vec<Value> = files
        .into_iter()
        .map(|(path, text)| {
            let issue = text.as_deref().and_then(|t| validate(&path, t).err());
            let mut file = json!({"path": path, "text": text});
            if let Some(issue) = issue {
                file["issue"] = format!("Error: {issue}").into();
            }
            file
        })
        .collect();
    Ok(stringify(&files.into()))
}

pub fn processes(args: &[String]) -> i32 {
    match run(args) {
        Ok(said) => {
            out(&(said + "\n"));
            0
        }
        Err(why) => {
            err(&format!("Processes: Error: {why}\n"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_has_gits_own_id() {
        // printf 'hé\n' | git hash-object --stdin
        assert_eq!(blob_id(""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(
            blob_id("hello\n"),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
    }

    #[test]
    fn every_default_is_valid() {
        for (path, text) in defaults() {
            assert_eq!(validate(&path, &text), Ok(()));
        }
        assert!(validate("config.json", "{\"reviews\":{}}").is_err());
    }
}
