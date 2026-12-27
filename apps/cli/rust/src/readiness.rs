//! How ready a repository is for an agent (#36), read from its files: no model and no network, so the
//! same files get the same levels 1 to 4 on any Mac. Level 5's one criterion is the agent's own runs, read
//! from this Mac's record of them. Five levels, everyone at 1; the next is reached by passing 80% of the
//! current one's criteria (and Level 5 by 80% of its own too). What can't be answered is not applicable.

use crate::js::{self, Re, re};
use crate::json::{parse_json, str_of};
use crate::places::set;
use crate::project::{PROCESSES, config, process_path};
use crate::run::{Broken, ask};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

const LEVELS: [&str; 5] = [
    "Functional",
    "Documented",
    "Standardized",
    "Optimized",
    "Autonomous",
];

const STYLE: &str = "Style and validation";
const BUILD: &str = "Build system";
const TESTING: &str = "Testing";
const DOCS: &str = "Documentation";
const ENVIRONMENT: &str = "Development environment";
const DEBUGGING: &str = "Debugging and observability";
const SECURITY: &str = "Security";
const TASKS: &str = "Task discovery";
const PRODUCT: &str = "Product and experimentation";
pub const PILLARS: [&str; 9] = [
    STYLE,
    BUILD,
    TESTING,
    DOCS,
    ENVIRONMENT,
    DEBUGGING,
    SECURITY,
    TASKS,
    PRODUCT,
];

/// Why git didn't answer.
pub struct GitError {
    pub message: String,
    status: Option<i32>,
    too_much: bool,
}

/// `git -C dir`, whatever repository a git hook's environment names. Anything but a clean exit is an
/// error that says what went wrong: no git, over a minute, more than 64 MiB said, or git's own last line.
/// The repository may be someone else's: its own config can't name a program for git to run while it lists
/// files (`core.fsmonitor`).
pub fn git(dir: &str, args: &[&str]) -> Result<String, GitError> {
    let mut command = Command::new("git");
    command
        .args(["-C", dir, "-c", "core.fsmonitor=false"])
        .args(args);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command.env("LC_ALL", "C"); // its messages in English: one of them is matched below
    let said = ask(&mut command, b"", Duration::from_secs(60), 64 * 1024 * 1024);
    let (message, status) = match &said {
        Ok(said) if said.ok() => return Ok(said.text()),
        Ok(said) => {
            let error = said.error();
            let lines = || error.split('\n').map(js::trim).filter(|l| !l.is_empty());
            // Its error, not the hint it prints after one (a blank line, then an indented command).
            let why = lines()
                .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
                .or_else(|| lines().next_back());
            let ended = || {
                let name = args.first().unwrap_or(&"");
                let code = said.code.map_or("by a signal".into(), |c| c.to_string());
                format!("git {name} ended {code}")
            };
            (why.map_or_else(ended, Into::into), said.code)
        }
        Err(e) if e.is_missing() => ("git isn't on your PATH".into(), None),
        Err(Broken::TimedOut) => (format!("git took over a minute in {dir}"), None),
        Err(e) => (e.to_string(), None),
    };
    Err(GitError {
        message,
        status,
        too_much: matches!(said, Err(Broken::TooMuch)),
    })
}

/// The top of the repository `dir` is in, by its real path: a folder inside it, a link to it and its name
/// in another letter case are all the same repository.
pub fn repository_top(dir: &str) -> Result<String, String> {
    let top = git(dir, &["rev-parse", "--show-toplevel"]).map_err(|e| {
        if e.message.contains("not a git repository") {
            format!("{dir} isn't a git repository")
        } else {
            e.message
        }
    })?;
    let top = top.strip_suffix('\n').unwrap_or(&top);
    fs::canonicalize(top)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| format!("{top}: {e}"))
}

/// Where to look for one item of an app. Any hit passes.
#[derive(Default)]
struct Probe {
    /// A file at the top of the app's folder or of the repository.
    file: Option<&'static Re>,
    /// A file anywhere in the app's folder, by its path from there.
    own: Option<&'static Re>,
    /// Text in the language's manifest and config files (`conf`), the app's or the root's.
    text: Option<&'static Re>,
    /// Text in what runs by itself: the Makefile, the root's scripts, the git hooks, the CI.
    auto: Option<&'static Re>,
    /// Text in the app's source files.
    src: Option<&'static Re>,
    /// A requirements file at the top of the app's folder whose every requirement names its version.
    pinned: Option<&'static str>,
    /// The language brings it: why.
    always: Option<&'static str>,
}

/// Where to look, and the fix when it isn't there.
type Item = (Probe, &'static str);

struct Language {
    name: &'static str,
    manifest: &'static Re,
    source: &'static Re,
    conf: &'static [&'static str],
    lint: Item,
    types: Item,
    tests: Item,
    lock: Item,
    format: Item,
    runtime: Item,
    log: Item,
}

macro_rules! probe {
    ($($field:ident: $value:expr),*) => {
        Probe { $($field: Some($value),)* ..Probe::default() }
    };
}

/// The first whose manifest a folder holds is its language: a Rails app's package.json doesn't make it
/// JavaScript.
static LANGUAGES: LazyLock<[Language; 6]> = LazyLock::new(|| {
    const COMPILED: &str = "The compiler checks types";
    [
        Language {
            name: "Rust",
            manifest: re!(r"^Cargo\.toml$"),
            source: re!(r"\.rs$"),
            conf: &["Cargo.toml"],
            lint: (
                probe!(file: re!(r"^\.?clippy\.toml$"), text: re!(r"^\[(workspace\.)?lints", "m"),
                    auto: re!("clippy")),
                "Run cargo clippy -- -D warnings in a hook or in CI",
            ),
            types: (probe!(always: COMPILED), ""),
            tests: (
                probe!(src: re!(r"#\[(cfg\(test\)|test|tokio::test)\]")),
                "Add #[test] functions beside the code, run by cargo test",
            ),
            lock: (probe!(file: re!(r"^Cargo\.lock$")), "Commit Cargo.lock"),
            format: (
                probe!(file: re!(r"^\.?rustfmt\.toml$"), auto: re!("cargo fmt|rustfmt")),
                "Run cargo fmt --check in a hook or in CI",
            ),
            runtime: (
                probe!(file: re!(r"^rust-toolchain(\.toml)?$"), text: re!(r"^rust-version\s*=", "m")),
                "Add rust-toolchain.toml, or rust-version in Cargo.toml",
            ),
            log: (
                probe!(text: re!(r"^(log|tracing|slog|env_logger)\b", "m")),
                "Log through the log or tracing crate, not println!",
            ),
        },
        Language {
            name: "Go",
            manifest: re!(r"^go\.mod$"),
            source: re!(r"\.go$"),
            conf: &["go.mod"],
            lint: (
                probe!(file: re!(r"^\.golangci\.(ya?ml|toml|json)$"),
                    auto: re!("golangci-lint|go vet|staticcheck")),
                "Add .golangci.yml, or run go vet in a hook or in CI",
            ),
            types: (probe!(always: COMPILED), ""),
            tests: (
                probe!(own: re!(r"_test\.go$")),
                "Add _test.go files, run by go test ./...",
            ),
            lock: (probe!(always: "go.mod pins each version"), ""),
            format: (
                probe!(file: re!(r"^\.golangci\.(ya?ml|toml|json)$"),
                    auto: re!("gofmt|gofumpt|goimports|go fmt")),
                "Run gofmt -l in a hook or in CI",
            ),
            runtime: (
                probe!(text: re!(r"^(go|toolchain) \S+", "m")),
                "Add the go directive to go.mod",
            ),
            log: (
                probe!(src: re!(r#""log(\/slog)?"|go\.uber\.org\/zap|zerolog|logrus"#)),
                "Log through log/slog, not fmt.Println",
            ),
        },
        Language {
            name: "Java",
            manifest: re!(r"^(pom\.xml|build\.gradle(\.kts)?)$"),
            source: re!(r"\.(java|kt)$"),
            conf: &["pom.xml", "build.gradle", "build.gradle.kts"],
            lint: (
                probe!(file: re!(r"^(checkstyle|pmd|detekt)\.(xml|yml)$"),
                    text: re!("checkstyle|pmd|spotbugs|errorprone|detekt|ktlint", "i")),
                "Add Checkstyle or SpotBugs to the build",
            ),
            types: (probe!(always: COMPILED), ""),
            tests: (
                probe!(own: re!(r"(^|\/)src\/test\/.+\.(java|kt)$")),
                "Add tests under src/test",
            ),
            lock: (
                probe!(file: re!(r"^(gradle\.lockfile|gradlew|mvnw)$")),
                "Commit the build wrapper (mvnw or gradlew), or gradle.lockfile",
            ),
            format: (
                probe!(text: re!("spotless|google-java-format|ktlint|ktfmt", "i")),
                "Add Spotless to the build, with its check in a hook or in CI",
            ),
            runtime: (
                probe!(file: re!(r"^(\.java-version|\.sdkmanrc|\.tool-versions)$"),
                    text: re!(r"maven\.compiler\.(source|release)|<release>|sourceCompatibility|[tT]oolchain")),
                "Name the Java version in the build (maven.compiler.release, or a Gradle toolchain)",
            ),
            log: (
                probe!(text: re!("slf4j|log4j|logback", "i"),
                    src: re!(r"java\.util\.logging|org\.slf4j")),
                "Log through SLF4J, not System.out",
            ),
        },
        Language {
            name: "Ruby",
            manifest: re!("^Gemfile$"),
            source: re!(r"\.rb$"),
            conf: &["Gemfile"],
            lint: (
                probe!(file: re!(r"^\.(rubocop|standard)\.yml$"), text: re!("rubocop|standard")),
                "Add RuboCop: the gem and a .rubocop.yml",
            ),
            types: (
                probe!(file: re!(r"^(Steepfile|rbs_collection\.yaml)$"), own: re!(r"^sorbet\/"),
                    text: re!(r"sorbet|steep|\brbs\b")),
                "Add Sorbet or Steep",
            ),
            tests: (
                probe!(own: re!(r"(^|\/)(spec|test)\/.*_(spec|test)\.rb$")),
                "Add specs under spec/ or tests under test/",
            ),
            lock: (probe!(file: re!(r"^Gemfile\.lock$")), "Commit Gemfile.lock"),
            format: (
                probe!(file: re!(r"^\.(rubocop|standard)\.yml$"),
                    text: re!("rubocop|standard|rufo|syntax_tree")),
                "Add RuboCop or Standard, which format too",
            ),
            runtime: (
                probe!(file: re!(r"^(\.ruby-version|\.tool-versions)$"), text: re!(r#"^ruby ['"]"#, "m")),
                "Add .ruby-version",
            ),
            log: (
                probe!(text: re!("lograge|semantic_logger"),
                    src: re!(r"Logger\.new|Rails\.logger|SemanticLogger")),
                "Log through Logger, not puts",
            ),
        },
        Language {
            name: "Python",
            manifest: re!(r"^(pyproject\.toml|setup\.py|requirements\.txt|Pipfile)$"),
            source: re!(r"\.py$"),
            conf: &[
                "pyproject.toml",
                "setup.cfg",
                "tox.ini",
                "setup.py",
                "requirements.txt",
                "requirements-dev.txt",
                "Pipfile",
            ],
            lint: (
                probe!(file: re!(r"^(\.?ruff\.toml|\.flake8|\.?pylintrc)$"),
                    text: re!(r"\[tool\.(ruff|pylint|flake8)|\[flake8\]|^(ruff|flake8|pylint)\b", "m")),
                "Add Ruff: [tool.ruff] in pyproject.toml",
            ),
            types: (
                probe!(file: re!(r"^(\.?mypy\.ini|pyrightconfig\.json)$"),
                    text: re!(r"\[tool\.(mypy|pyright|ty)\b|\[mypy\]|^(mypy|pyright)\b", "m")),
                "Add mypy or Pyright: [tool.mypy] in pyproject.toml",
            ),
            tests: (
                probe!(own: re!(r"(^|\/)(test_[^/]*|[^/]*_test|tests)\.py$|(^|\/)tests?\/[^/]+\.py$")),
                "Add tests/test_*.py, run by pytest",
            ),
            lock: (
                probe!(file: re!(r"^(uv\.lock|poetry\.lock|Pipfile\.lock|pdm\.lock)$"),
                    pinned: "requirements.txt"),
                "Commit a lockfile (uv.lock, poetry.lock) or a pinned requirements.txt",
            ),
            format: (
                probe!(file: re!(r"^(\.?ruff\.toml|\.style\.yapf)$"),
                    text: re!(r"\[tool\.(ruff|black|yapf)|^(ruff|black|yapf)\b", "m")),
                "Add Ruff or Black: [tool.ruff] in pyproject.toml",
            ),
            runtime: (
                probe!(file: re!(r"^(\.python-version|\.tool-versions|runtime\.txt)$"),
                    text: re!("requires-python|python_requires")),
                "Add requires-python to pyproject.toml, or .python-version",
            ),
            log: (
                probe!(src: re!(r"^[ \t]*(import|from)[ \t]+(logging|structlog|loguru)\b", "m")),
                "Log through logging, not print",
            ),
        },
        Language {
            name: "JavaScript/TypeScript",
            manifest: re!(r"^package\.json$"),
            source: re!(r"\.[cm]?[jt]sx?$"),
            conf: &["package.json"],
            lint: (
                probe!(file: re!(r"^(eslint\.config\.\w+|\.eslintrc(\.\w+)?|biome\.jsonc?|\.oxlintrc\.json)$"),
                    text: re!(r#""(eslint|@biomejs\/biome|oxlint|standard|xo)"\s*:|"eslintConfig""#)),
                "Add ESLint: the package and an eslint.config.js",
            ),
            types: (
                probe!(file: re!(r"^(tsconfig(\.\w+)?|jsconfig)\.json$"),
                    text: re!(r#""(typescript|flow-bin)"\s*:"#)),
                "Add TypeScript: the package and a tsconfig.json",
            ),
            tests: (
                probe!(own: re!(r"(\.|\/)(test|spec)\.[cm]?[jt]sx?$|(^|\/)(__tests__|tests?)\/.+\.[cm]?[jt]sx?$")),
                "Add *.test.ts files and a test script that runs them",
            ),
            lock: (
                probe!(file: re!(r"^(pnpm-lock\.yaml|package-lock\.json|npm-shrinkwrap\.json|yarn\.lock|bun\.lockb?)$")),
                "Commit the lockfile (pnpm-lock.yaml, package-lock.json or yarn.lock)",
            ),
            format: (
                probe!(file: re!(r"^(\.prettierrc(\.\w+)?|prettier\.config\.\w+|biome\.jsonc?|dprint\.json)$"),
                    text: re!(r#""(prettier|@biomejs\/biome|dprint)"\s*:"#)),
                "Add Prettier: the package and a prettier.config.mjs",
            ),
            runtime: (
                probe!(file: re!(r"^(\.nvmrc|\.node-version|\.tool-versions)$"),
                    text: re!(r#""(engines|volta|packageManager)"\s*:"#)),
                "Add .nvmrc, or engines in package.json",
            ),
            log: (
                probe!(text: re!(r#""(pino|winston|bunyan|loglevel|consola|log4js|tslog)"\s*:"#)),
                "Log through a logging library (pino), not console.log",
            ),
        },
    ]
});

// shortcut: an app is a manifest at most two folders down (apps/web), not a workspace's own list; read
// pnpm-workspace.yaml, Cargo's members and go.work when a project nests them deeper.
const APP_DEPTH: usize = 3;
// shortcut: an app's first 300 source files are read, in path order; index them if a criterion ever
// needs every file of a large app.
const SOURCES_READ: usize = 300;
/// The most of any file that is read: a config file, a README or a workflow is far smaller.
const READ_CAP: u64 = 1024 * 1024;
/// The most files a repository may list, and the most bytes read of them all: past either, it is refused
/// instead of half read. Many files at the cap would otherwise take minutes and the memory.
const MAX_FILES: usize = 100_000;
const MAX_BYTES: usize = 256 * 1024 * 1024;

fn ci() -> &'static Re {
    re!(
        r"^(\.github\/workflows\/[^/]+\.ya?ml|\.gitlab-ci\.yml|\.circleci\/config\.yml|Jenkinsfile|azure-pipelines\.yml|bitbucket-pipelines\.yml|\.buildkite\/pipeline\.ya?ml|\.travis\.yml)$"
    )
}

fn hooks() -> &'static Re {
    re!(
        r"^(\.husky\/[^/_][^/]*|\.pre-commit-config\.ya?ml|\.?lefthook\.ya?ml|\.githooks\/[^/]+|\.overcommit\.yml)$"
    )
}

/// What runs by itself: the CI, the git hooks, the root's scripts.
fn is_auto(f: &str) -> bool {
    let scripts = re!(r"^([Mm]akefile|[Jj]ustfile|Taskfile\.ya?ml|package\.json)$");
    ci().test(f) || hooks().test(f) || scripts.test(f)
}

/// Where a test runner's options live, at any depth.
fn is_test_config(f: &str) -> bool {
    re!(r"(^|\/)((vitest|jest|playwright|cypress)\.config\.\w+|pytest\.ini|pyproject\.toml|setup\.cfg|tox\.ini|nextest\.toml|pom\.xml|build\.gradle(\.kts)?|Gemfile|package\.json|\.rspec)$").test(f)
}

fn readme() -> &'static Re {
    re!(r"^readme(\.(md|rst|txt|adoc))?$", "i")
}

fn agent_file() -> &'static Re {
    re!(r"^(?:\.blockodile\/instructions\.md|(\.claude\/)?(CLAUDE|AGENTS)\.md)$")
}

/// An app that is end-to-end or integration tests as a whole, by its folder's own name (e2e, web-e2e).
fn is_e2e_folder(dir: &str) -> bool {
    re!(r"(^|\/)(([^/]+[-_])?e2e|integration|integration[-_]tests?|acceptance|cypress|playwright)$")
        .test(dir)
}

/// An end-to-end or integration test, by its path inside its app: a folder or a file named as one,
/// Cargo's tests/. A folder named just `integration` counts at the app's top or in its tests folder only:
/// under src it is product code (src/integration/slack.ts).
fn is_e2e_file(path: &str) -> bool {
    re!(r"(^|\/)(e2e|integration[-_]tests?|acceptance|cypress|playwright)\/.|^((tests?|__tests__|specs?)\/)?integration\/.|[._](e2e|integration)[._-](test|spec)\.|_integration_test\.|(^|\/)tests\/[^/]+\.rs$").test(path)
}

fn is_e2e_config(f: &str) -> bool {
    re!(r"(^|\/)(playwright|cypress)\.config\.\w+$").test(f)
}

/// Gone since it was listed (deleted, not committed yet), or a link put in its place: as if absent.
fn is_gone(e: &std::io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP)
    )
}

/// The error's own name, for a message.
pub fn errno(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(libc::EACCES) => "EACCES".into(),
        Some(libc::EPERM) => "EPERM".into(),
        Some(libc::EISDIR) => "EISDIR".into(),
        Some(libc::ENOTDIR) => "ENOTDIR".into(),
        _ => e.to_string(),
    }
}

/// Every requirement of a requirements file names one version (`==`) or its hash, and there is one.
fn is_pinned(text: &str) -> bool {
    let text = text.replace("\\\n", " ");
    let requirements: Vec<String> = text
        .split('\n')
        .map(|line| re!(r"(^|\s)#.*$").replace(line, |_| String::new()))
        .map(|line| js::trim(&line).to_string())
        // shortcut: an option line (-r other.txt, -e a folder) is not looked into; follow -r when a
        // project splits its pins.
        .filter(|line| !line.is_empty() && !line.starts_with('-'))
        .collect();
    let named = |line: &String| line.contains("==") || line.contains("--hash=");
    !requirements.is_empty() && requirements.iter().all(named)
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// `path` inside `dir`, none when it isn't in it. `""` is the top.
fn inside<'p>(dir: &str, path: &'p str) -> Option<&'p str> {
    if dir.is_empty() {
        return Some(path);
    }
    path.strip_prefix(dir)?.strip_prefix('/')
}

struct App {
    dir: String,
    language: &'static Language,
    files: Vec<String>,
}

impl App {
    fn at(&self, path: &str) -> String {
        if self.dir.is_empty() {
            path.into()
        } else {
            format!("{}/{path}", self.dir)
        }
    }

    fn sources(&self) -> impl Iterator<Item = &String> {
        self.files.iter().filter(|f| self.language.source.test(f))
    }
}

struct Repo {
    dir: String,
    files: Vec<String>,
    /// The listed paths that are links: named in a reason, never read.
    links: Vec<String>,
    listed: HashSet<String>,
    apps: Vec<App>,
    /// Where a Playwright or Cypress config's tests are, and what names them: its `testDir` when that is
    /// a plain string, else the specs under its own folder (a `.test.` file there may be a unit test).
    specs: Vec<(String, &'static Re)>,
    texts: RefCell<HashMap<String, Rc<str>>>,
    most: usize,
    used: Cell<usize>,
    /// Why it is refused: a file that is there and can't be read is not a missing item.
    refused: RefCell<Option<String>>,
}

impl Repo {
    fn new(dir: &str, max_files: usize, max_bytes: usize) -> Result<Self, String> {
        let dir = repository_top(dir)?;
        let over = || {
            format!("{dir} has over {max_files} files, more than readiness lists: it is refused")
        };
        // What git tracks or would: never what it ignores, and never through a linked folder (git lists
        // the link, not what is behind it).
        let args = [
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ];
        let said = git(&dir, &args).map_err(|e| if e.too_much { over() } else { e.message })?;
        // Never looked into, even where git doesn't ignore them: dependencies and build output.
        let skipped =
            re!(r"(^|\/)(node_modules|\.git|dist|build|target|\.next|\.venv|venv|__pycache__)\/");
        let mut paths: Vec<&str> = said
            .split('\0')
            .filter(|f| !f.is_empty() && !skipped.test(f))
            .collect();
        paths.sort_unstable_by(|a, b| js::order(a, b));
        paths.dedup();
        if paths.len() > max_files {
            return Err(over());
        }
        let (mut files, mut links) = (Vec::new(), Vec::new());
        for path in paths {
            // A link is never read: it may point outside the repository, or at /dev/zero. A folder, a pipe
            // and what is gone are left out.
            match fs::symlink_metadata(Path::new(&dir).join(path)) {
                Ok(stat) if stat.is_file() => files.push(path.to_string()),
                Ok(stat) if stat.is_symlink() => links.push(path.to_string()),
                Ok(_) => {}
                Err(e) if is_gone(&e) => {}
                Err(e) => return Err(format!("can't read {path}: {}", errno(&e))),
            }
        }
        let mut repo = Self {
            listed: files.iter().cloned().collect(),
            dir,
            files,
            links,
            apps: vec![],
            specs: vec![],
            texts: RefCell::default(),
            most: max_bytes,
            used: Cell::new(0),
            refused: RefCell::default(),
        };
        repo.apps = repo.find_apps();
        repo.specs = repo.find_specs();
        Ok(repo)
    }

    /// The first reason it can't be scored, if there is one.
    fn whole(&self) -> Result<(), String> {
        self.refused.borrow().clone().map_or(Ok(()), Err)
    }

    /// A listed file's text, its first `READ_CAP` bytes; empty for any other path.
    fn read(&self, path: &str) -> Rc<str> {
        if let Some(text) = self.texts.borrow().get(path) {
            return Rc::clone(text);
        }
        let text: Rc<str> = self.load(path).into();
        self.texts
            .borrow_mut()
            .insert(path.into(), Rc::clone(&text));
        text
    }

    fn load(&self, path: &str) -> String {
        if !self.listed.contains(path) || self.refused.borrow().is_some() {
            return String::new();
        }
        let refuse = |why: String| {
            *self.refused.borrow_mut() = Some(why);
            String::new()
        };
        if self.used.get() >= self.most {
            return refuse(format!(
                "{} has more than {} bytes to read, more than readiness reads: it is refused",
                self.dir, self.most
            ));
        }
        // Not through a link put there since it was listed, and never waiting on a pipe.
        let read = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(Path::new(&self.dir).join(path))
            .and_then(|file| {
                let mut bytes = Vec::new();
                if file.metadata()?.is_file() {
                    file.take(READ_CAP).read_to_end(&mut bytes)?;
                }
                Ok(bytes)
            });
        match read {
            Ok(bytes) => {
                self.used.set(self.used.get() + bytes.len());
                String::from_utf8_lossy(&bytes).into_owned()
            }
            Err(e) if is_gone(&e) => String::new(),
            Err(e) => refuse(format!("can't read {path}: {}", errno(&e))),
        }
    }

    fn first(&self, passes: impl Fn(&str) -> bool) -> Option<String> {
        self.files.iter().find(|f| passes(f)).cloned()
    }

    fn file(&self, re: &Re) -> Option<String> {
        self.first(|f| re.test(f))
    }

    /// The first file matching `re` whose text matches `text`.
    fn says(&self, re: &Re, text: &Re) -> Option<String> {
        self.first(|f| re.test(f) && text.test(&self.read(f)))
    }

    /// The first file matching `re` with something in it.
    fn filled(&self, re: &Re) -> Option<String> {
        self.first(|f| re.test(f) && !js::trim(&self.read(f)).is_empty())
    }

    /// A manifest of any app that names a library matching `re`.
    fn manifest(&self, re: &Re) -> Option<String> {
        self.apps
            .iter()
            .flat_map(|app| app.language.conf.iter().map(|c| app.at(c)))
            .find(|path| re.test(&self.read(path)))
    }

    /// `missing`, unless a link has the name: it is never read, and "no such file" would be false.
    fn or_link(&self, re: &Re, missing: &str) -> String {
        self.links
            .iter()
            .find(|f| re.test(f))
            .map_or_else(|| missing.into(), |f| format!("{f} is a link: not read"))
    }

    fn find_apps(&self) -> Vec<App> {
        // Folders that hold other projects' manifests: fixtures and examples, not this repository's apps.
        let not_an_app =
            re!(r"(^|\/)(tests?|fixtures|testdata|examples?|docs?|vendor|third_party)\/");
        // By folder, in order.
        let mut dirs: BTreeMap<Vec<u16>, (&str, &'static Language)> = BTreeMap::new();
        for language in &*LANGUAGES {
            for f in &self.files {
                if !language.manifest.test(base(f))
                    || f.split('/').count() > APP_DEPTH
                    || not_an_app.test(f)
                {
                    continue;
                }
                let dir = folder(f);
                // Any project may list Python tools in a requirements.txt: Python's only with a .py file
                // under it (app/main.py). A folder Rust, Go, Java or Ruby holds stays theirs (asked
                // first).
                let is_python = |py: &String| py.ends_with(".py") && inside(dir, py).is_some();
                if base(f) == "requirements.txt" && !self.files.iter().any(is_python) {
                    continue;
                }
                let key = dir.encode_utf16().collect();
                dirs.entry(key).or_insert((dir, language));
            }
        }
        // A workspace's root only holds its apps together.
        let cargo = self.read("Cargo.toml");
        let workspace = self.listed.contains("pnpm-workspace.yaml")
            || re!(r#""workspaces"\s*:"#).test(&self.read("package.json"))
            || (re!(r"^\[workspace\]", "m").test(&cargo)
                && !re!(r"^\[package\]", "m").test(&cargo));
        if workspace && dirs.len() > 1 {
            dirs.remove(&vec![]);
        }
        dirs.into_values()
            .map(|(dir, language)| App {
                dir: dir.into(),
                language,
                files: self
                    .files
                    .iter()
                    .filter_map(|f| inside(dir, f).map(Into::into))
                    .collect(),
            })
            .collect()
    }

    fn find_specs(&self) -> Vec<(String, &'static Re)> {
        self.files
            .iter()
            .filter(|f| is_e2e_config(f))
            .map(|config| {
                let text = self.read(config);
                let named = re!(r#"testDir\s*:\s*['"`]([^'"`$]+)['"`]"#).exec(&text);
                let test_dir = named.as_ref().map(|m| m.text(1));
                let dir = js::join([js::dirname(config), test_dir.unwrap_or(".")]);
                let dir = dir.strip_suffix('/').unwrap_or(&dir);
                let re = if test_dir.is_some() {
                    re!(r"\.(test|spec)\.[cm]?[jt]sx?$")
                } else {
                    re!(r"\.(spec|cy)\.[cm]?[jt]sx?$")
                };
                (if dir == "." { "" } else { dir }.into(), re)
            })
            .collect()
    }

    /// A file of the end-to-end or integration tests: what Integration tests passes on, and Unit tests
    /// never does. Judged by its path inside its own app, so `packages/e2e` is one whole and
    /// `apps/api/integration/` is its app's.
    fn end_to_end(&self, path: &str) -> bool {
        // The apps a path is in are each other's prefixes, and sorted: the last is its own.
        let own = self
            .apps
            .iter()
            .rev()
            .find_map(|a| Some((a.dir.as_str(), inside(&a.dir, path)?)));
        let (dir, rest) = own.unwrap_or(("", path));
        is_e2e_folder(dir)
            || is_e2e_file(rest)
            || self
                .specs
                .iter()
                .any(|(dir, re)| inside(dir, path).is_some() && re.test(path))
    }

    /// Where `probe` finds its item for `app`: never in an end-to-end file when `unit`.
    fn find(&self, app: &App, probe: &Probe, unit: bool) -> Option<String> {
        if let Some(why) = probe.always {
            return Some(why.into());
        }
        let mine = |f: &str| !unit || !self.end_to_end(&app.at(f));
        if let Some(re) = probe.file {
            let top = |files: &[String]| {
                files
                    .iter()
                    .find(|f| !f.contains('/') && re.test(f))
                    .cloned()
            };
            let hit = top(&app.files).map(|f| app.at(&f));
            if let Some(hit) = hit.or_else(|| top(&self.files)) {
                return Some(hit);
            }
        }
        if let Some(re) = probe.own
            && let Some(hit) = app.files.iter().find(|f| re.test(f) && mine(f))
        {
            return Some(app.at(hit));
        }
        if let Some(file) = probe.pinned
            && is_pinned(&self.read(&app.at(file)))
        {
            return Some(app.at(file));
        }
        if let Some(re) = probe.text {
            let hit = app
                .language
                .conf
                .iter()
                .flat_map(|c| [app.at(c), (*c).into()])
                .find(|c| re.test(&self.read(c)));
            if hit.is_some() {
                return hit;
            }
        }
        if let Some(re) = probe.auto
            && let Some(hit) = self.first(|f| is_auto(f) && re.test(&self.read(f)))
        {
            return Some(hit);
        }
        let re = probe.src?;
        app.sources()
            .take(SOURCES_READ)
            .find(|f| mine(f) && re.test(&self.read(&app.at(f))))
            .map(|f| app.at(f))
    }
}

/// How a criterion came out.
struct Outcome {
    result: &'static str,
    /// Why, in one line: what was found, or what is missing. Names and counts, never a file's text.
    reason: String,
    /// How to fix it, when it failed.
    fix: Option<String>,
    /// How many of what it checks pass (a monorepo's apps, else 1), unless not applicable.
    count: Option<(usize, usize)>,
}

fn not_applicable(reason: impl Into<String>) -> Outcome {
    Outcome {
        result: "n/a",
        reason: reason.into(),
        fix: None,
        count: None,
    }
}

fn passed(reason: impl Into<String>) -> Outcome {
    Outcome {
        result: "passed",
        reason: reason.into(),
        fix: None,
        count: Some((1, 1)),
    }
}

fn failed(reason: impl Into<String>, fix: impl Into<String>) -> Outcome {
    Outcome {
        result: "failed",
        reason: reason.into(),
        fix: Some(fix.into()),
        count: Some((0, 1)),
    }
}

/// Passes where it was found; else fails as `missing`, with `fix`.
fn has(found: Option<String>, missing: impl Into<String>, fix: &str) -> Outcome {
    found.map_or_else(|| failed(missing, fix), passed)
}

/// Checked in each app: passes when every one has it, and counts those that do. `unit`: for unit tests, an
/// end-to-end package isn't one of the apps and an end-to-end file isn't a test.
fn per_app(repo: &Repo, item: fn(&Language) -> &Item, unit: bool) -> Outcome {
    if repo.apps.is_empty() {
        return not_applicable(
            "No JavaScript/TypeScript, Python, Rust, Go, Java or Ruby project found",
        );
    }
    let apps: Vec<&App> = repo
        .apps
        .iter()
        .filter(|a| !unit || !is_e2e_folder(&a.dir))
        .collect();
    if apps.is_empty() {
        return not_applicable("Only end-to-end tests found");
    }
    let found: Vec<Option<String>> = apps
        .iter()
        .map(|app| repo.find(app, &item(app.language).0, unit))
        .collect();
    let missing: Vec<&App> = apps
        .iter()
        .zip(&found)
        .filter(|(_, at)| at.is_none())
        .map(|(app, _)| *app)
        .collect();
    // Not found in an app whose sources weren't all read says how far it looked.
    let cut = |app: &App| {
        (item(app.language).0.src.is_some() && app.sources().count() > SOURCES_READ)
            .then(|| format!("its first {SOURCES_READ} source files"))
    };
    let count = Some((apps.len() - missing.len(), apps.len()));
    if missing.is_empty() {
        let one = found
            .into_iter()
            .flatten()
            .next()
            .filter(|_| apps.len() == 1);
        return Outcome {
            count,
            ..passed(one.unwrap_or_else(|| format!("In all {} apps", apps.len())))
        };
    }
    let reason = if apps.len() == 1 {
        let cut = cut(apps[0]).map(|c| format!(" in {c}"));
        format!("Not found{}", cut.unwrap_or_default())
    } else {
        let names: Vec<String> = missing
            .iter()
            .map(|a| {
                let dir = if a.dir.is_empty() { "." } else { &a.dir };
                let cut = cut(a).map(|c| format!(" ({c})"));
                format!("{dir}{}", cut.unwrap_or_default())
            })
            .collect();
        format!("Missing in {}", names.join(", "))
    };
    let fixes = js::unique(missing.iter().map(|a| item(a.language).1));
    Outcome {
        count,
        ..failed(reason, fixes.join("; "))
    }
}

/// The engine's record of ended runs (`usage.jsonl`): this repository's last 10, 80% of them done.
fn agent_runs(repo: &Repo, ledger: &Path) -> Outcome {
    let text = match fs::read(ledger) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return not_applicable("No record of the agent's runs on this Mac");
        }
        Err(e) => {
            return not_applicable(format!("Can't read {}: {}", ledger.display(), errno(&e)));
        }
    };
    let url = match git(&repo.dir, &["config", "--get", "remote.origin.url"]) {
        Ok(url) => url,
        // Exit 1 is git's "no such key"; anything else is why the origin couldn't be asked for.
        Err(e) if e.status == Some(1) => String::new(),
        Err(e) => return not_applicable(e.message),
    };
    let project = re!(r"[:/]([^/:]+\/[^/]+?)(?:\.git)?\/?$").exec(js::trim(&url));
    let Some(project) = project.as_ref().map(|m| m.text(1)) else {
        return not_applicable("No origin remote to find its runs by");
    };
    // A line cut short is left out.
    let recorded: Vec<(String, String)> = text
        .split('\n')
        .filter_map(parse_json)
        .filter_map(|run| {
            let text = |key: &str| run.get(key)?.as_str().map(String::from);
            Some((js::lower(&text("project")?), text("status")?))
        })
        .collect();
    let here: Vec<&str> = recorded
        .iter()
        .filter(|(p, _)| *p == js::lower(project))
        .map(|(_, status)| status.as_str())
        .collect();
    // Not "the agent hasn't run here": the engine records a run of a ticket that names no repository under
    // its key's prefix (ABC-12 under ABC), so a run here can be under another name.
    if here.is_empty() {
        let others = if recorded.is_empty() {
            "none recorded yet".into()
        } else {
            format!("{} recorded, for other projects", recorded.len())
        };
        return not_applicable(format!("No run recorded for {project} ({others})"));
    }
    // A run you cancelled and one an API error cut off say nothing of the repository.
    let runs: Vec<&str> = here
        .into_iter()
        .filter(|s| !["cancelled", "api-error"].contains(s))
        .collect();
    let runs = &runs[runs.len().saturating_sub(10)..];
    if runs.is_empty() {
        return not_applicable(format!(
            "Every run recorded for {project} was cancelled or cut off"
        ));
    }
    let done = runs.iter().filter(|s| **s == "done").count();
    let reason = format!("{done} of its last {} runs ended done", runs.len());
    if done * 5 >= runs.len() * 4 {
        return passed(reason);
    }
    failed(
        reason,
        "Read why a run stopped (blockodile tail <id>) and put what it lacked in .blockodile/instructions.md",
    )
}

fn project_processes(repo: &Repo) -> Outcome {
    let mut missing: Vec<String> = PROCESSES
        .iter()
        .map(|(name, _)| process_path(name))
        .filter(|path| js::trim(&repo.read(&format!(".blockodile/{path}"))).is_empty())
        .collect();
    let settings = parse_json(&repo.read(".blockodile/config.json"));
    if !settings.is_some_and(|s| config().read(&s).is_ok()) {
        missing.push("config.json".into());
    }
    if missing.is_empty() {
        return passed("Six processes and valid .blockodile/config.json");
    }
    failed(
        format!(
            "Missing or incomplete in .blockodile: {}",
            missing.join(", ")
        ),
        "Open Processes and set up or complete the listed files.",
    )
}

/// Id, name, level, pillar, and how it is checked.
type Rule = (
    &'static str,
    &'static str,
    usize,
    &'static str,
    fn(&Repo) -> Outcome,
);

const NO_CI: &str = "No CI configuration";

/// Every criterion but the agent's own runs, in the order it is listed.
const RULES: [Rule; 26] = [
    ("readme", "README", 1, DOCS, |r| {
        has(
            r.filled(readme()),
            r.or_link(readme(), "No README at the root"),
            "Add a README.md: what the project is and how to run it",
        )
    }),
    ("lint", "Linter", 1, STYLE, |r| {
        per_app(r, |l| &l.lint, false)
    }),
    ("types", "Type checker", 1, STYLE, |r| {
        per_app(r, |l| &l.types, false)
    }),
    ("unit-tests", "Unit tests", 1, TESTING, |r| {
        per_app(r, |l| &l.tests, true)
    }),
    ("lockfile", "Lockfile", 1, BUILD, |r| {
        per_app(r, |l| &l.lock, false)
    }),
    ("gitignore", ".gitignore", 1, ENVIRONMENT, |r| {
        has(
            r.file(re!(r"^\.gitignore$")),
            "No .gitignore at the root",
            "Add a .gitignore for build output, dependencies and local env files",
        )
    }),
    ("agent-instructions", "Agent instructions", 2, DOCS, |r| {
        has(
            r.filled(agent_file()),
            r.or_link(
                agent_file(),
                "No project instructions in .blockodile/instructions.md, CLAUDE.md or AGENTS.md",
            ),
            "Describe how to build and test in .blockodile/instructions.md",
        )
    }),
    (
        "readme-commands",
        "README shows its commands",
        2,
        DOCS,
        |r| {
            has(
                r.says(
                    readme(),
                    re!(r"^[ \t]*(```|~~~|\$ |\.\. code)|::[ \t]*$", "m"),
                ),
                r.or_link(readme(), "The README has no command in a code block"),
                "Put the install, test and run commands in the README, in a code block",
            )
        },
    ),
    ("pre-commit", "Pre-commit hooks", 2, STYLE, |r| {
        let named = re!(r#""(simple-git-hooks|pre-commit|lint-staged)"\s*:"#);
        has(
            r.file(hooks())
                .or_else(|| r.says(re!(r"^package\.json$"), named)),
            "No git hook in the repository",
            "Add a pre-commit hook that runs the linter and the formatter (husky, pre-commit or lefthook)",
        )
    }),
    ("format", "Formatter", 2, STYLE, |r| {
        per_app(r, |l| &l.format, false)
    }),
    (
        "runtime-pinned",
        "Runtime version pinned",
        2,
        ENVIRONMENT,
        |r| per_app(r, |l| &l.runtime, false),
    ),
    ("issue-templates", "Issue templates", 2, TASKS, |r| {
        has(
            r.file(re!(
                r"^\.github\/ISSUE_TEMPLATE(\/.+|\.md)$|^\.gitlab\/issue_templates\/.+",
                "i"
            )),
            "No issue template",
            "Add .github/ISSUE_TEMPLATE/ with a form for a bug and one for a feature",
        )
    }),
    ("ci", "CI checks", 3, BUILD, |r| {
        has(
            r.file(ci()),
            NO_CI,
            "Add a CI workflow that runs the linter, the type checker and the tests on every pull request",
        )
    }),
    ("integration-tests", "Integration tests", 3, TESTING, |r| {
        has(
            r.first(|f| is_e2e_config(f) || r.end_to_end(f)),
            "No integration or end-to-end tests",
            "Add tests that run the parts together, in an e2e or integration folder",
        )
    }),
    ("secret-scanning", "Secret scanning", 3, SECURITY, |r| {
        let own =
            re!(r"^(\.gitleaks\.toml|\.gitleaksignore|\.secrets\.baseline|\.gitguardian\.ya?ml)$");
        let named = re!(
            "gitleaks|trufflehog|detect-secrets|git-secrets|ggshield|secretlint",
            "i"
        );
        has(
            r.file(own)
                .or_else(|| r.first(|f| is_auto(f) && named.test(&r.read(f)))),
            "No secret scanner in a hook or in CI",
            "Scan for secrets before each commit or in CI (gitleaks or detect-secrets in a pre-commit hook)",
        )
    }),
    (
        "dependency-updates",
        "Dependency updates",
        3,
        SECURITY,
        |r| {
            has(
            r.file(re!(
                r"^(\.github\/dependabot\.ya?ml|(\.github\/)?renovate\.json5?|\.renovaterc(\.json5?)?)$"
            )),
            "Nothing opens pull requests for outdated dependencies",
            "Add .github/dependabot.yml or renovate.json",
        )
        },
    ),
    ("pr-template", "Pull request template", 3, TASKS, |r| {
        has(
            r.file(re!(
                r"^(\.github\/|docs\/)?pull_request_template(\.md|\/.+)$|^\.gitlab\/merge_request_templates\/.+",
                "i"
            )),
            "No pull request template",
            "Add .github/pull_request_template.md: what changed, why, how it was tested",
        )
    }),
    ("codeowners", "Code owners", 3, TASKS, |r| {
        has(
            r.file(re!(r"^(\.github\/|\.gitlab\/|docs\/)?CODEOWNERS$")),
            "No CODEOWNERS file",
            "Add .github/CODEOWNERS naming who reviews each part",
        )
    }),
    (
        "dev-environment",
        "Reproducible environment",
        3,
        ENVIRONMENT,
        |r| {
            has(
            r.file(re!(
                r"^(\.devcontainer\/devcontainer\.json|\.devcontainer\.json|(docker-)?compose(\.\w+)?\.ya?ml|Dockerfile|flake\.nix|shell\.nix|devbox\.json)$"
            )),
            "Nothing sets the project up from nothing",
            "Add a dev container, a compose file or a Nix shell that sets the project up",
        )
        },
    ),
    ("logging", "Logging", 3, DEBUGGING, |r| {
        per_app(r, |l| &l.log, false)
    }),
    ("ci-cache", "CI caches its work", 4, BUILD, |r| {
        let missing = if r.file(ci()).is_some() {
            "CI caches nothing between runs"
        } else {
            NO_CI
        };
        has(
            r.says(ci(), re!("cache|turbo|sccache|bazel", "i")),
            missing,
            "Cache dependencies and build output in CI (the setup action's cache option, or a build cache)",
        )
    }),
    ("flaky-tests", "Flaky-test detection", 4, TESTING, |r| {
        let retried = re!(
            r#"\bretr(y|ies)\b["']?\s*[:=(]|retryTimes|rerunfailures|--reruns|test-retry|rerunFailingTestsCount|rspec-retry|--rerun-fails"#,
            "i"
        );
        has(
            r.first(|f| {
                // Not package.json: a dependency named p-retry retries requests, not tests.
                let config = is_test_config(f) && !f.ends_with("package.json");
                (config || ci().test(f)) && retried.test(&r.read(f))
            }),
            "No test is retried when it fails",
            "Retry a failed test and report it as flaky (the test runner's retry option)",
        )
    }),
    ("coverage", "Test coverage measured", 4, TESTING, |r| {
        let own = re!(
            r"^(\.?codecov\.ya?ml|\.coveragerc|\.nycrc(\.json)?|\.c8rc(\.json)?|\.simplecov|tarpaulin\.toml)$"
        );
        let measured = re!(
            r"coverage|jacoco|simplecov|tarpaulin|llvm-cov|-coverprofile|pytest-cov|--cov\b",
            "i"
        );
        let says = |f: &str| (is_test_config(f) || is_auto_or_ci(f)) && measured.test(&r.read(f));
        has(
            r.file(own).or_else(|| r.first(says)),
            "Test coverage is not measured",
            "Measure test coverage (the test runner's coverage option) and fail under a threshold",
        )
    }),
    ("error-tracking", "Error tracking", 4, DEBUGGING, |r| {
        has(
            r.manifest(re!(
                "sentry|bugsnag|rollbar|honeybadger|airbrake|opentelemetry|dd-trace|newrelic",
                "i"
            )),
            "No error tracking or tracing library in a manifest",
            "Report errors from the running app to an error tracker, or trace it with OpenTelemetry",
        )
    }),
    ("feature-flags", "Feature flags", 4, PRODUCT, |r| {
        has(
            r.manifest(re!(
                r#"openfeature|launchdarkly|unleash|growthbook|flagsmith|flipt|statsig|gem ["']flipper"#,
                "i"
            )),
            "No feature flag library in a manifest",
            "Put risky changes behind feature flags (an OpenFeature provider)",
        )
    }),
    ("analytics", "Product analytics", 4, PRODUCT, |r| {
        has(
            r.manifest(re!(
                r"posthog|amplitude|mixpanel|@segment\/|plausible|umami|matomo|ahoy_matey",
                "i"
            )),
            "No analytics library in a manifest",
            "Measure how the product is used (an analytics library), so a change's effect shows",
        )
    }),
];

/// The CI and the root's scripts, not the git hooks: a hook measures no coverage.
fn is_auto_or_ci(f: &str) -> bool {
    is_auto(f) && !hooks().test(f)
}

struct Criterion {
    id: &'static str,
    name: &'static str,
    level: usize,
    pillar: &'static str,
    outcome: Outcome,
}

impl Criterion {
    fn value(&self) -> Value {
        let mut c = json!({
            "id": self.id,
            "name": self.name,
            "level": self.level,
            "pillar": self.pillar,
            "result": self.outcome.result,
            "reason": printable(&self.outcome.reason),
        });
        if let Some(fix) = &self.outcome.fix {
            c["fix"] = fix.as_str().into();
        }
        if let Some((some, all)) = self.outcome.count {
            c["count"] = json!([some, all]);
        }
        c
    }
}

/// A file's name, a folder's and git's own words are the repository's to choose: without the characters a
/// terminal would obey. One line in, one line out (a line break is one of them).
pub fn printable(s: &str) -> String {
    s.replace(char::is_control, "?")
}

/// `ledger`: the engine's `usage.jsonl`, for the one criterion about the agent's own runs.
pub fn score_repository(dir: &str, ledger: &Path) -> Result<Value, String> {
    score(&Repo::new(dir, MAX_FILES, MAX_BYTES)?, ledger)
}

fn score(repo: &Repo, ledger: &Path) -> Result<Value, String> {
    let mut criteria: Vec<Criterion> = RULES
        .iter()
        .map(|&(id, name, level, pillar, check)| Criterion {
            id,
            name,
            level,
            pillar,
            outcome: check(repo),
        })
        .collect();
    for (id, name, level, pillar, outcome) in [
        (
            "project-processes",
            "Project processes",
            4,
            DOCS,
            project_processes(repo),
        ),
        (
            "agent-runs",
            "The agent's runs end done",
            5,
            TESTING,
            agent_runs(repo, ledger),
        ),
    ] {
        criteria.push(Criterion {
            id,
            name,
            level,
            pillar,
            outcome,
        });
    }
    repo.whole()?;
    let rate = |of: &dyn Fn(&Criterion) -> bool| {
        let results = || criteria.iter().filter(|c| of(c)).map(|c| c.outcome.result);
        let passed = results().filter(|r| *r == "passed").count();
        (passed, results().filter(|r| *r != "n/a").count())
    };
    let levels = [1, 2, 3, 4, 5].map(|level| rate(&|c| c.level == level));
    // 80% of a level's criteria reach the next: one at a time, so a level is never skipped.
    let reached = |(passed, total): (usize, usize)| passed * 5 >= total * 4;
    let mut level = 1;
    while level < 5 && reached(levels[level - 1]) {
        level += 1;
    }
    // Level 5 is the agent working alone: it also takes 80% of Level 5's own criteria, and they have to
    // apply (a ruling on #36: files alone never say an agent's runs end done).
    let top = levels[4];
    let held = level == 5 && !(top.1 > 0 && reached(top));
    if held {
        level = 4;
    }
    let need = |(passed, total): (usize, usize)| (total * 4).div_ceil(5).saturating_sub(passed);
    let ids = |of: &dyn Fn(&Criterion) -> bool| -> Vec<&str> {
        criteria
            .iter()
            .filter(|c| of(c))
            .map(|c| c.id)
            .take(3)
            .collect()
    };
    let own = |c: &Criterion| c.level == 5 && c.outcome.result != "passed";
    let next = if let Some(first) = criteria.iter().find(|c| held && own(c)) {
        let what = if first.outcome.result == "n/a" {
            "the agent has to have run here"
        } else {
            "the agent's runs here have to end done"
        };
        json!({
            "level": 5,
            "name": LEVELS[4],
            "need": need(top).max(1),
            "criteria": ids(&own),
            "why": format!("{what}: {}", printable(&first.outcome.reason)),
        })
    } else if level < 5 {
        json!({
            "level": level + 1,
            "name": LEVELS[level],
            "need": need(levels[level - 1]),
            "criteria": ids(&|c| c.level == level && c.outcome.result == "failed"),
        })
    } else {
        Value::Null
    };
    let (passed, total) = rate(&|_| true);
    let apps: Vec<String> = repo
        .apps
        .iter()
        .map(|a| if a.dir.is_empty() { "." } else { &a.dir })
        .map(printable)
        .collect();
    let levels: Vec<Value> = levels
        .iter()
        .zip(LEVELS)
        .enumerate()
        .map(|(i, ((passed, total), name))| {
            json!({"level": i + 1, "name": name, "passed": passed, "total": total})
        })
        .collect();
    let pillars = PILLARS.map(|pillar| {
        let (passed, total) = rate(&|c| c.pillar == pillar);
        json!({"pillar": pillar, "passed": passed, "total": total})
    });
    let criteria: Vec<Value> = criteria.iter().map(Criterion::value).collect();
    Ok(json!({
        "level": level,
        "name": LEVELS[level - 1],
        "passed": passed,
        "total": total,
        "apps": apps,
        "levels": levels,
        "pillars": pillars,
        "criteria": criteria,
        "next": next,
    }))
}

/// What a project's setup is drafted from.
pub struct Evidence {
    pub sources: Vec<String>,
    /// Every file and link Git lists.
    pub files: Vec<String>,
    pub docs: Vec<String>,
    /// How its tests are run, each with what has to be installed first.
    pub commands: Vec<(String, Option<String>)>,
}

/// Reuses the report's bounded local inventory. Only fixed commands are suggested, never script bodies.
pub fn setup_evidence(dir: &str) -> Result<Evidence, String> {
    const MANAGERS: [(&str, &str); 12] = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("package-lock.json", "npm"),
        ("Cargo.toml", "cargo"),
        ("go.mod", "go"),
        ("uv.lock", "uv"),
        ("poetry.lock", "poetry"),
        ("requirements.txt", "pip"),
        ("pom.xml", "maven"),
        ("Gemfile", "bundler"),
    ];
    let repo = Repo::new(dir, MAX_FILES, MAX_BYTES)?;
    let state = set("AUTOPILOT_STATE").unwrap_or_default();
    let report = score(&repo, &Path::new(&state).join("usage.jsonl"))?;
    let mut sources = vec![format!(
        "Readiness · Level {} · {}",
        report["level"],
        str_of(&report, "name")
    )];
    for language in &*LANGUAGES {
        let source = repo
            .file(language.source)
            .or_else(|| repo.first(|f| language.manifest.test(base(f))));
        if let Some(source) = source {
            sources.push(format!("{} · {}", language.name, printable(&source)));
        }
    }
    sources.push(repo.file(ci()).map_or_else(
        || "No CI detected".into(),
        |ci| format!("CI · {}", printable(&ci)),
    ));
    let docs: Vec<String> = repo
        .files
        .iter()
        .filter(|f| {
            re!(r"^(README(?:\.\w+)?|CONTRIBUTING\.md|docs\/.+\.md)$", "i").test(f)
                && re!(r"^[\w./-]+$").test(f)
                && f.len() <= 160
        })
        .take(10)
        .cloned()
        .collect();
    sources.extend(docs.iter().map(|f| format!("Documentation · {f}")));
    for (file, tool) in MANAGERS {
        if let Some(hit) = repo.first(|f| base(f) == file) {
            sources.push(format!("{tool} · {}", printable(&hit)));
        }
    }
    let mut commands: Vec<(String, Option<String>)> = Vec::new();
    let has_file = |f: &str| repo.listed.contains(f);
    let mut test = |sources: &mut Vec<String>, command: String, file: &str, install| {
        sources.push(format!("{command} · {file}"));
        commands.push((command, install));
    };
    if has_file("package.json") {
        if let Some(package) = parse_json(&repo.read("package.json")) {
            let named = str_of(&package, "packageManager");
            let named = re!("^(pnpm|npm|yarn|bun)(?:@|$)").exec(named);
            let declared = named.as_ref().map(|m| m.text(1));
            let locked = || {
                MANAGERS[..5]
                    .iter()
                    .find(|(file, _)| has_file(file))
                    .map(|(_, tool)| *tool)
            };
            let manager = declared.or_else(locked).unwrap_or("npm");
            let inferred = if declared.is_some() {
                ""
            } else {
                " (inferred)"
            };
            sources.push(format!("{manager}{inferred} · package.json"));
            let script = package.pointer("/scripts/test").and_then(Value::as_str);
            // `npm init` writes a placeholder that always fails.
            if script.is_some_and(|s| !js::trim(s).is_empty() && !s.contains("no test specified")) {
                // `bun test` is Bun's own runner, not the script.
                let run = if manager == "bun" { "run test" } else { "test" };
                let install = if manager == "npm" && has_file("package-lock.json") {
                    "npm ci".into()
                } else {
                    format!("{manager} install")
                };
                let command = format!("{manager} {run}");
                test(&mut sources, command, "package.json", Some(install));
            }
        } else {
            sources.push("Cannot parse package.json".into());
        }
    }
    let makefile = repo.read("Makefile");
    for (target, re) in [
        ("test", re!(r"^test[ \t]*:(?!:?=)", "m")),
        ("check", re!(r"^check[ \t]*:(?!:?=)", "m")),
    ] {
        if re.test(&makefile) {
            test(&mut sources, format!("make {target}"), "Makefile", None);
        }
    }
    for (file, command) in [
        ("Cargo.toml", "cargo test"),
        ("go.mod", "go test ./..."),
        ("pom.xml", "mvn test"),
    ] {
        if has_file(file) {
            test(&mut sources, command.into(), file, None);
        }
    }
    let pytest = ["pytest.ini", "pyproject.toml", "requirements.txt"]
        .into_iter()
        .find(|f| (*f == "pytest.ini" && has_file(f)) || re!(r"\bpytest\b").test(&repo.read(f)));
    if let Some(file) = pytest {
        test(&mut sources, "pytest".into(), file, None);
    }
    if commands.is_empty() {
        sources.push("No root test command detected".into());
    }
    repo.whole()?;
    let Repo {
        mut files, links, ..
    } = repo;
    files.extend(links);
    Ok(Evidence {
        sources,
        files,
        docs,
        commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_over_a_limit_is_refused() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("blockodile-readiness-{}", std::process::id()));
        let text = |e: std::io::Error| e.to_string();
        fs::create_dir_all(&dir).map_err(text)?;
        let name = dir.to_string_lossy().into_owned();
        git(&name, &["init", "-q"]).map_err(|e| e.message)?;
        for file in ["README.md", "package.json"] {
            fs::write(dir.join(file), "{\"a\": 1}").map_err(text)?;
        }
        let nothing = Path::new("/nowhere");
        let refused = |files, bytes| {
            let scored = Repo::new(&name, files, bytes).and_then(|r| score(&r, nothing));
            scored.err().unwrap_or_default()
        };
        assert_eq!(refused(2, 100), "");
        assert!(refused(1, 100).contains("has over 1 files"));
        assert!(refused(2, 4).contains("has more than 4 bytes to read"));
        fs::remove_dir_all(&dir).map_err(text)
    }
}
