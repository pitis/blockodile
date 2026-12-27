//! `blockodile apply`: installs the CLI and the engine into your own folder, puts the hook into each
//! agent's settings and registers Chrome's host. `--off` takes it out. `sudo blockodile apply --lock`
//! writes each agent's managed hook with a root-owned CLI; `--unlock` takes that out.

use crate::agent_settings::{AGENTS, claude_managed, claude_state};
use crate::agents::Agent;
use crate::engine::is_root;
use crate::json::{Object, pretty};
use crate::places::{
    EXTENSION_ORIGIN, MAC, NATIVE_HOST, engine, engine_dir, launcher, lock_dir, root_dir, under,
    user_dir, user_home,
};
use crate::run::{ask, err, hand_over, out, sha256};
use crate::settings::{at, lstat};
use crate::time::now_millis;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, Metadata, Permissions};
use std::io::{ErrorKind, IsTerminal, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, chown, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

/// What apply wrote at `path`: a file's hash, a link's target, or an agent whose own settings hold our
/// hooks (`--off` takes only those out). `backup`: what was there before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Entry {
    path: PathBuf,
    sha256: Option<String>,
    symlink: Option<PathBuf>,
    backup: Option<PathBuf>,
    merged: Option<String>,
}

impl Entry {
    fn read(v: &Value) -> Option<Self> {
        let text = |key: &str| v.get(key).and_then(Value::as_str).map(String::from);
        Some(Self {
            path: text("path")?.into(),
            sha256: text("sha256"),
            symlink: text("symlink").map(Into::into),
            backup: text("backup").map(Into::into),
            merged: text("merged"),
        })
    }

    fn write(&self) -> Value {
        let mut o = json!({"path": self.path.to_string_lossy()});
        for (key, value) in [
            ("sha256", self.sha256.as_deref().map(Into::into)),
            (
                "symlink",
                self.symlink.as_deref().map(Path::to_string_lossy),
            ),
            ("backup", self.backup.as_deref().map(Path::to_string_lossy)),
            ("merged", self.merged.as_deref().map(Into::into)),
        ] {
            if let Some(value) = value {
                o[key] = Value::String(value.into_owned());
            }
        }
        o
    }
}

/// What a record lists: none when there is no record that can be read.
fn read_record(path: &Path) -> Option<Vec<Entry>> {
    let json: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let files = json.get("files")?.as_array()?;
    Some(files.iter().filter_map(Entry::read).collect())
}

fn is_file(path: &Path) -> bool {
    lstat(path).is_some_and(|m| m.is_file())
}

fn hash(path: &Path) -> Result<String> {
    fs::read(path).map(sha256).map_err(at(path))
}

// ---- what is installed ----

fn program_in(dir: &Path) -> PathBuf {
    dir.join("lib/blockodile")
}

/// This program, by its real path.
fn myself() -> Result<PathBuf> {
    std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| format!("can't find this program: {e}"))
}

/// The engine's files beside `program`: in an install (`lib/agent`), or in the repo it was built in
/// (`apps/cli/dist` → the root). What the guards hash, and the example config. Plain files only, never
/// through a symlink: anything running as you can plant a link in the repo, and the guards would hash what
/// it points at. shortcut: a link swapped in between this walk and the read isn't caught; read through an
/// fd opened with O_NOFOLLOW if someone installs from a repo others can write to.
fn engine_files(program: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    fn walk(root: &Path, dir: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
        let full = root.join(dir);
        if !lstat(&full).is_some_and(|m| m.is_dir()) {
            return Ok(());
        }
        for entry in fs::read_dir(&full).map_err(at(&full))? {
            let entry = entry.map_err(at(&full))?;
            let path = dir.join(entry.file_name());
            let kind = entry.file_type().map_err(at(&entry.path()))?;
            if kind.is_dir() {
                walk(root, &path, found)?;
            } else if kind.is_file() {
                found.push(path);
            }
        }
        Ok(())
    }
    let Some(dir) = program.parent() else {
        return Ok(vec![]);
    };
    let repo = dir.ancestors().nth(3).map(Path::to_path_buf);
    let from = [Some(dir.join("agent")), repo]
        .into_iter()
        .flatten()
        .find(|d| d.join("autopilot.sh").exists());
    let Some(from) = from.filter(|d| is_file(&d.join("autopilot.sh"))) else {
        return Ok(vec![]);
    };
    let mut files = vec![PathBuf::from("autopilot.sh")];
    if is_file(&from.join("config.example.env")) {
        files.push("config.example.env".into());
    }
    walk(&from, Path::new("hooks"), &mut files)?;
    walk(&from, Path::new("prompts"), &mut files)?;
    let mut providers = vec![];
    walk(&from, Path::new("providers"), &mut providers)?;
    providers.retain(|f| f.extension().is_some_and(|e| e == "sh" || e == "md"));
    files.extend(providers);
    files.sort();
    Ok(files
        .into_iter()
        .map(|rel| (from.join(&rel), rel))
        .map(|(abs, rel)| (rel, abs))
        .collect())
}

/// The Lock (`sudo blockodile apply --lock`): `locked`, its managed hook is in place as apply writes it;
/// `current`, its CLI is the build you installed; `hooks_locked`, Claude Code's managed settings, whoever
/// wrote them, switch off the hooks a run carries in `--settings` (Autopilot starts no run while they do).
pub struct Lock {
    pub locked: bool,
    pub current: bool,
    pub hooks_locked: bool,
}

pub fn lock_state() -> Lock {
    let root = root_dir();
    let folder = under(&root, lock_dir());
    let path = claude_managed(&root);
    let file = is_file(&path).then(|| fs::read(&path).ok()).flatten();
    // One Claude Code can't read either locks nothing.
    let settings: Value = file
        .as_deref()
        .and_then(|f| serde_json::from_slice(f).ok())
        .unwrap_or_default();
    let on = |key: &str| settings.get(key) == Some(&Value::Bool(true));
    let recorded = read_record(&folder.join("applied.json"))
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.path == path)
        .and_then(|e| e.sha256);
    let bin = lock_dir().join("bin/blockodile");
    let ours = Agent::ClaudeCode.managed(&bin.to_string_lossy(), &root);
    let locked = file.is_some_and(|f| {
        recorded == Some(sha256(&f)) && ours.first().is_some_and(|m| m.content.as_bytes() == f)
    });
    let build = |dir: &Path| hash(&program_in(dir)).ok();
    Lock {
        locked,
        current: locked && build(&folder).is_some_and(|b| Some(b) == build(&user_dir())),
        hooks_locked: on("allowManagedHooksOnly") || on("disableAllHooks"),
    }
}

/// Your own Claude Code settings: `on`, the hook `blockodile apply` merged in; `missing` (or unreadable);
/// or `off`, all hooks turned off.
pub fn user_hook_state() -> &'static str {
    fs::read(Agent::ClaudeCode.settings())
        .ok()
        .and_then(|text| serde_json::from_slice::<Object>(&text).ok())
        .map_or("missing", |s| {
            claude_state(&s, &launcher().to_string_lossy())
        })
}

// ---- writing safely ----

/// The first existing parent of `path` that someone else could swap under us (owned by none of `owners`,
/// or writable by group or world), as a message; none when every parent is safe. Missing parents are ours
/// to create. The Lock's owners are root only; your install's, root and you.
fn check_parents(
    path: &Path,
    owners: &[u32],
    stat: impl Fn(&Path) -> Option<(u32, u32)>,
) -> Option<String> {
    let (_, bad) = path
        .ancestors()
        .skip(1)
        .filter_map(|d| Some((stat(d)?, d)))
        .find(|((uid, mode), _)| !owners.contains(uid) || mode & 0o022 != 0)?;
    let who = if owners.len() > 1 {
        "you or root"
    } else {
        "root"
    };
    Some(format!(
        "{} is not owned by {who} or is writable by others",
        bad.display()
    ))
}

/// Who may own the folders written under; none: they are not checked (a test's root).
struct Parents(Option<Vec<u32>>);

impl Parents {
    fn problem(&self, path: &Path) -> Option<String> {
        let stat = |d: &Path| fs::metadata(d).ok().map(|m| (m.uid(), m.mode()));
        check_parents(path, self.0.as_ref()?, stat)
    }
}

/// The umask may have masked the creation mode.
fn claim(path: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(path, Permissions::from_mode(mode)).map_err(at(path))?;
    if is_root() {
        chown(path, Some(0), Some(0)).map_err(at(path))?;
    }
    Ok(())
}

/// Creates `dir` and any missing parents as 0755 (root-owned under sudo).
fn make_dirs(dir: &Path) -> Result<()> {
    if dir.exists() {
        return Ok(());
    }
    if let Some(parent) = dir.parent() {
        make_dirs(parent)?;
    }
    fs::create_dir(dir).map_err(at(dir))?;
    claim(dir, 0o755)
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// `<file>.bak`, or a timestamped name when that exists: a backup is never overwritten.
fn backup_name(file: &Path) -> PathBuf {
    let name = beside(file, ".bak");
    if lstat(&name).is_none() {
        return name;
    }
    beside(file, &format!(".bak.{}", now_millis()))
}

fn write_new(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    // One left by a crash.
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(at(path)(e)),
        _ => {}
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .and_then(|mut f| f.write_all(content))
        .map_err(at(path))
}

type Check = fn(&Path) -> Result<()>;

struct Writer {
    parents: Parents,
    before: BTreeMap<PathBuf, Entry>,
    done: Vec<Entry>,
}

impl Writer {
    /// Writes `content` to `file` safely: every existing parent owned by you or root (root only, for the
    /// Lock) and not writable by others, no symlink at the target, a temp file in the same dir with the
    /// mode and owner set explicitly (and passed to `check` first, whose error keeps the old file), a file
    /// that is not ours moved to a backup, then the temp file renamed over it.
    fn put(&mut self, file: &Path, content: &[u8], mode: u32, check: Option<Check>) -> Result<()> {
        let refuse = |why: &str| Err(format!("refusing to write {}: {why}", file.display()));
        if let Some(problem) = self.parents.problem(file) {
            return refuse(&problem);
        }
        let stat = lstat(file);
        if stat.as_ref().is_some_and(Metadata::is_symlink) {
            return refuse("it is a symlink");
        }
        let want = sha256(content);
        let have = stat.is_some().then(|| hash(file)).transpose()?;
        let known = self.before.get(file);
        let mut entry = Entry {
            path: file.into(),
            sha256: Some(want.clone()),
            backup: known.and_then(|e| e.backup.clone()),
            ..Entry::default()
        };
        if let Some(stat) = stat.filter(|_| have.as_ref() == Some(&want)) {
            // Only when it changes something: a chmod moves the ctime, by which the engine guards the
            // program.
            if stat.mode() & 0o7777 != mode || (is_root() && (stat.uid(), stat.gid()) != (0, 0)) {
                claim(file, mode)?;
            }
            out(&format!("unchanged {}\n", file.display()));
            self.done.push(entry);
            return Ok(());
        }
        if let Some(dir) = file.parent() {
            make_dirs(dir)?;
        }
        let tmp = beside(file, &format!(".{}.tmp", std::process::id()));
        let ready = write_new(&tmp, content, mode)
            .and_then(|()| claim(&tmp, mode))
            .and_then(|()| check.map_or(Ok(()), |check| check(&tmp)));
        if let Err(why) = ready {
            let _ = fs::remove_file(&tmp);
            return Err(why);
        }
        if have.is_some() && known.and_then(|e| e.sha256.as_ref()) != have.as_ref() {
            let backup = backup_name(file);
            fs::rename(file, &backup).map_err(at(file))?;
            out(&format!("backed up → {}\n", backup.display()));
            entry.backup = Some(backup);
        }
        fs::rename(&tmp, file).map_err(at(file))?;
        out(&format!("wrote {}\n", file.display()));
        self.done.push(entry);
        Ok(())
    }

    /// Takes out what an install from before the CLI was one program had: a copy of Node and a bundle, only
    /// as we wrote them. Last: the old engine knows by the bundle that it is installed, so it stays
    /// until nothing of that engine is left.
    fn retire_node(&mut self, at_dir: &Path) -> Result<()> {
        for file in ["node", "lib/blockodile.mjs"].map(|f| at_dir.join(f)) {
            let Some(entry) = self.before.get(&file) else {
                continue;
            };
            if is_file(&file) && Some(hash(&file)?) == entry.sha256 {
                put_back(entry)?;
            } else if lstat(&file).is_some() {
                continue;
            }
            self.before.remove(&file);
        }
        Ok(())
    }

    /// The CLI into `at`: this program and its launcher, which names `real` (`at` as the system sees it).
    /// Returns the launcher as written.
    fn program(&mut self, at_dir: &Path, real: &Path, fix: &str) -> Result<PathBuf> {
        let me = myself()?;
        let bytes = fs::read(&me).map_err(at(&me))?;
        // The copy is run first, and only one that runs replaces the working program.
        self.put(&program_in(at_dir), &bytes, 0o755, Some(runs))?;
        let launcher = at_dir.join("bin/blockodile");
        self.put(
            &launcher,
            launcher_script(real, fix).as_bytes(),
            0o755,
            None,
        )?;
        Ok(launcher)
    }

    /// A PATH entry for the launcher, only where nobody else could replace it; never over another install.
    fn link_on_path(&mut self, launcher: &Path) -> Result<()> {
        let link = user_home().join(".local/bin/blockodile");
        let (Some(bin), Some(ours)) = (link.parent(), launcher.parent()) else {
            return Ok(());
        };
        let name = link.display();
        let hint = format!("add {} to your PATH to run blockodile", ours.display());
        if let Some(problem) = self.parents.problem(&link) {
            out(&format!("not linked {name}: {problem}; {hint}\n"));
            return Ok(());
        }
        if lstat(&link).is_none() {
            make_dirs(bin)?;
            symlink(launcher, &link).map_err(at(&link))?;
            out(&format!("wrote {name}\n"));
        } else if fs::read_link(&link).is_ok_and(|to| to == launcher) {
            out(&format!("unchanged {name}\n"));
        } else {
            out(&format!("kept {name}: it is another install; {hint}\n"));
            return Ok(());
        }
        self.done.push(Entry {
            path: link.clone(),
            symlink: Some(launcher.into()),
            ..Entry::default()
        });
        let path = std::env::var_os("PATH").unwrap_or_default();
        if !std::env::split_paths(&path).any(|d| d.components().eq(bin.components())) {
            out(&format!(
                "not on your PATH: {} (add it in your shell's profile to type blockodile)\n",
                bin.display()
            ));
        }
        Ok(())
    }
}

/// Changes an agent's own settings file in place: only what `change` does to it, nothing else of yours,
/// never a backup (the file stays yours). A missing file starts empty; one that isn't a JSON object, or
/// whose hooks aren't in a shape we know, is left as it is. A symlink (a dotfiles manager's) is written
/// through, so the link stays. The entry `--off` reverses it by, or none.
fn merge_into(agent: Agent, bin: Option<&str>, parents: &Parents) -> Result<Option<Entry>> {
    let file = agent.settings();
    let keep = |why: &str| {
        out(&format!("not changed {}: {why}\n", file.display()));
        Ok(None)
    };
    let real = if lstat(&file).is_some_and(|m| m.is_symlink()) {
        match fs::canonicalize(&file) {
            Ok(real) => real,
            Err(e) => return keep(&e.to_string()),
        }
    } else {
        file.clone()
    };
    let text = match fs::read_to_string(&real) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) if e.kind() == ErrorKind::InvalidData => {
            return keep("it isn't JSON Blockodile can read");
        }
        Err(e) => return keep(&e.to_string()),
    };
    let before = match text.as_deref().map(str::trim) {
        None | Some("") => Object::new(),
        Some(text) => match serde_json::from_str(text) {
            Ok(before) => before,
            Err(_) => return keep("it isn't JSON Blockodile can read"),
        },
    };
    if let Some(problem) = parents.problem(&real) {
        return keep(&problem);
    }
    let after = match bin {
        Some(bin) => agent.with_hooks(&before, bin),
        None => agent.without_hooks(&before),
    };
    let Ok(after) = after else {
        return keep("its hooks aren't in a shape Blockodile can read");
    };
    let entry = Entry {
        path: file.clone(),
        merged: Some(agent.name().into()),
        ..Entry::default()
    };
    if text.is_some() && after == before {
        out(&format!("unchanged {}\n", file.display()));
        return Ok(Some(entry));
    }
    if let Some(dir) = real.parent() {
        make_dirs(dir)?;
    }
    let mode = lstat(&real).map_or(0o644, |m| m.mode() & 0o7777);
    let tmp = beside(&real, &format!(".{}.tmp", std::process::id()));
    write_new(&tmp, pretty(&after.into()).as_bytes(), mode)?;
    fs::rename(&tmp, &real).map_err(at(&real))?;
    out(&format!("wrote {}\n", file.display()));
    if let Some(note) = bin.and_then(|_| agent.note(&before)) {
        out(&format!("{note}\n"));
    }
    Ok(Some(entry))
}

fn runs(program: &Path) -> Result<()> {
    let said = ask(
        Command::new(program).arg("--help"),
        b"",
        Duration::from_secs(10),
        1024 * 1024,
    );
    let why = match said {
        Ok(said) if said.ok() => return Ok(()),
        Ok(said) => format!("it ended {:?}", said.code),
        Err(e) => e.to_string(),
    };
    Err(format!(
        "this program can't run from {} ({why})",
        program.display()
    ))
}

/// What every hook calls. A missing program exits 2: agents read the shell's 127 as an allow. `fix`: the
/// command that puts it back (`blockodile apply`, or the Lock's).
fn launcher_script(dir: &Path, fix: &str) -> String {
    let program = program_in(dir);
    [
        "#!/bin/sh",
        &format!("B=\"{}\"", program.display()),
        &format!("[ -x \"$B\" ] || {{ echo 'blockodile: program missing. Run \"{fix}\".' >&2; exit 2; }}"),
        // The hook path never exits 1 (agents read it as an allow): only 0 and 2 come out. The rest of the
        // CLI is the user's and keeps its statuses.
        "if [ \"$1\" = hook ]; then",
        // An agent can set env through project settings (DYLD_*, BLOCKODILE_HOME): the hook gets only what
        // it reads. No HOME: it takes the passwd entry's; the shell's is passed on for `~` in commands. A
        // variable an adapter starts to read must be added here.
        "  /usr/bin/env -i PATH=/usr/bin:/bin BLOCKODILE_SHELL_HOME=\"${HOME-}\" TMPDIR=\"${TMPDIR-}\" LANG=\"${LANG-}\" BLOCKODILE_RUN=\"${BLOCKODILE_RUN-}\" CLAUDE_CODE_SESSION_ATTENDED=\"${CLAUDE_CODE_SESSION_ATTENDED-}\" \"$B\" \"$@\"; s=$?",
        "  if [ $s -eq 0 ] || [ $s -eq 2 ]; then exit $s; fi",
        "  echo 'blockodile: program failed.' >&2; exit 2",
        "fi",
        "exec \"$B\" \"$@\"",
        "",
    ]
    .join("\n")
}

// ---- the command ----

/// Runs `write`, then always records what was written in `record`: a file left out would be taken for
/// someone else's next time.
fn recording(
    record: &Path,
    parents: Parents,
    write: impl FnOnce(&mut Writer) -> Result<()>,
) -> Result<()> {
    let previous = read_record(record);
    let before = previous
        .iter()
        .flatten()
        .map(|e| (e.path.clone(), e.clone()));
    let mut writer = Writer {
        parents,
        before: before.collect(),
        done: vec![],
    };
    let result = write(&mut writer);
    let Writer {
        parents,
        before,
        done,
    } = writer;
    let kept = previous
        .iter()
        .flatten()
        .filter(|e| before.contains_key(&e.path) && !done.iter().any(|d| d.path == e.path));
    let files: Vec<Value> = done.iter().chain(kept).map(Entry::write).collect();
    if let Some(problem) = parents.problem(record) {
        return result.and(Err(format!(
            "refusing to write {}: {problem}",
            record.display()
        )));
    }
    let recorded = (|| {
        if let Some(dir) = record.parent() {
            make_dirs(dir)?;
        }
        // Never somebody else's file in its place.
        if lstat(record).is_some() && previous.is_none() {
            fs::rename(record, backup_name(record)).map_err(at(record))?;
        }
        let tmp = beside(record, &format!(".{}.tmp", std::process::id()));
        write_new(&tmp, pretty(&json!({"files": files})).as_bytes(), 0o644)?;
        claim(&tmp, 0o644)?;
        fs::rename(&tmp, record).map_err(at(record))
    })();
    if recorded.is_ok() {
        out(&format!("wrote {}\n", record.display()));
    }
    result.and(recorded)
}

/// `blockodile apply`: the CLI, the engine and Chrome's host, in your folder.
fn install(parents: Parents) -> Result<()> {
    let dir = user_dir();
    let me = myself()?;
    recording(&dir.join("applied.json"), parents, |w| {
        let launcher = w.program(&dir, &dir, "blockodile apply")?;
        w.link_on_path(&launcher)?;

        let helper = me.with_file_name("terminal-pr");
        if is_file(&helper) {
            let bytes = fs::read(&helper).map_err(at(&helper))?;
            w.put(&dir.join("lib/terminal-pr"), &bytes, 0o755, None)?;
        }
        let engine = engine_files(&me)?;
        if engine.is_empty() {
            out("no Autopilot engine beside the CLI: the agent isn't installed\n");
        }
        for (rel, abs) in engine {
            let bytes = fs::read(&abs).map_err(at(&abs))?;
            let script = rel.extension().is_some_and(|e| e == "sh");
            let mode = if script { 0o755 } else { 0o644 };
            w.put(&engine_dir().join(rel), &bytes, mode, None)?;
        }
        w.retire_node(&dir)?;

        // Each agent here gets the hook in its own settings, the rest of them left as you wrote it.
        let here: Vec<Agent> = AGENTS.into_iter().filter(|a| a.is_here()).collect();
        for agent in &here {
            let entry = merge_into(*agent, Some(&launcher.to_string_lossy()), &w.parents)?;
            w.done.extend(entry);
        }
        if here.is_empty() {
            out("no agents found\n");
        }

        // Last, and skipped rather than refused: a Chrome folder others could swap costs the browser
        // extension, never the rest.
        if !MAC {
            return Ok(());
        }
        // Chrome's folder for your user: the host is yours, like the CLI it starts.
        let manifest = user_home()
            .join("Library/Application Support/Google/Chrome/NativeMessagingHosts")
            .join(format!("{NATIVE_HOST}.json"));
        let link = lstat(&manifest).is_some_and(|m| m.is_symlink());
        let problem = w.parents.problem(&manifest);
        if let Some(problem) = problem.or_else(|| link.then(|| "it is a symlink".into())) {
            out(&format!(
                "not registered {}: {problem}\n",
                manifest.display()
            ));
            return Ok(());
        }
        let host = pretty(&json!({
            "name": NATIVE_HOST,
            "description": "Blockodile",
            "path": launcher.to_string_lossy(),
            "type": "stdio",
            "allowed_origins": [EXTENSION_ORIGIN],
        }));
        w.put(&manifest, host.as_bytes(), 0o644, None)
    })
}

/// `sudo blockodile apply --lock`: a root-owned CLI and each detected agent's managed hook, nothing else.
fn lock(root: &Path, parents: Parents) -> Result<()> {
    let dir = under(root, lock_dir());
    recording(&dir.join("applied.json"), parents, |w| {
        w.program(&dir, lock_dir(), "sudo blockodile apply --lock")?;
        let bin = lock_dir().join("bin/blockodile");
        let here: Vec<Agent> = AGENTS.into_iter().filter(|a| a.is_here()).collect();
        if here.is_empty() {
            out("no agents found\n");
        }
        for agent in here {
            for file in agent.managed(&bin.to_string_lossy(), root) {
                w.put(&file.path, file.content.as_bytes(), 0o644, None)?;
            }
        }
        w.retire_node(&dir)
    })
}

/// Removes a file or link of ours, and puts back what was there before it.
fn put_back(e: &Entry) -> Result<()> {
    let name = e.path.display();
    fs::remove_file(&e.path).map_err(at(&e.path))?;
    match e.backup.as_ref().filter(|b| b.exists()) {
        Some(backup) => {
            fs::rename(backup, &e.path).map_err(at(&e.path))?;
            out(&format!("restored {name}\n"));
        }
        None => out(&format!("removed {name}\n")),
    }
    Ok(())
}

/// Takes out what `folder`'s record lists, then its folders that are left empty, deepest first.
fn take_out(folder: &Path, parents: &Parents) -> Result<()> {
    fn empty_dirs(dir: &Path) {
        if !lstat(dir).is_some_and(|m| m.is_dir()) {
            return;
        }
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            empty_dirs(&entry.path());
        }
        let _ = fs::remove_dir(dir); // only when empty
    }
    let record = folder.join("applied.json");
    let Some(files) = read_record(&record) else {
        out("nothing applied\n");
        return Ok(());
    };
    for e in files {
        let name = e.path.display();
        // An agent's own settings: only our hooks come out, the file stays.
        if let Some(merged) = &e.merged {
            if let Some(agent) = Agent::named(merged) {
                merge_into(agent, None, parents)?;
            }
            continue;
        }
        let Some(stat) = lstat(&e.path) else { continue };
        let same = match &e.symlink {
            Some(to) => fs::read_link(&e.path).is_ok_and(|now| now == *to),
            None => stat.is_file() && Some(hash(&e.path)?) == e.sha256,
        };
        if !same {
            out(&format!("kept {name}: changed since apply\n"));
            continue;
        }
        put_back(&e)?;
    }
    fs::remove_file(&record).map_err(at(&record))?;
    out(&format!("removed {}\n", record.display()));
    empty_dirs(folder);
    Ok(())
}

/// Who may own the folders written under: root alone for the Lock, else also you (none: a test's root,
/// not checked). Or why `apply` doesn't run as this user.
fn owners(
    locking: bool,
    root: bool,
    testing: bool,
    me: u32,
) -> std::result::Result<Option<Vec<u32>>, &'static str> {
    if locking && !testing && !root {
        return Err("the Lock needs sudo: sudo blockodile apply --lock\n");
    }
    // Under sudo your install, its link and your settings would end up root's.
    if !locking && root {
        return Err(
            "run it as yourself: blockodile apply (the Lock is sudo blockodile apply --lock)\n",
        );
    }
    let owners = if locking { vec![0] } else { vec![0, me] };
    Ok((!testing).then_some(owners))
}

pub fn apply(argv: &[String]) -> i32 {
    let mode = argv.first().map_or("", String::as_str);
    // `--policy` is gone: taken silently, the default would be applied where a file was named.
    let unknown = argv
        .iter()
        .enumerate()
        .find(|(i, a)| *i > 0 || !matches!(a.as_str(), "--off" | "--lock" | "--unlock"));
    if let Some((_, unknown)) = unknown {
        err(&format!(
            "blockodile apply: unknown option \"{unknown}\": it applies the default policy, and the hook adds this Mac's rules\n"
        ));
        return 1;
    }
    let locking = matches!(mode, "--lock" | "--unlock");
    let testing = std::env::var_os("BLOCKODILE_ROOT").is_some_and(|r| !r.is_empty());
    // SAFETY: it only answers.
    let me = unsafe { libc::getuid() };
    let parents = match owners(locking, is_root(), testing, me) {
        Ok(owners) => Parents(owners),
        Err(why) => {
            err(why);
            return 1;
        }
    };
    let root = root_dir();
    let done = match mode {
        "--lock" => lock(&root, parents),
        "--unlock" => take_out(&under(&root, lock_dir()), &parents),
        "--off" => take_out(&user_dir(), &parents),
        _ => install(parents),
    };
    if let Err(why) = done {
        err(&format!("blockodile apply: {why}\n"));
        return 1;
    }
    // In a terminal, the engine approves now, in its own dialog, any guard file that changed (this
    // install's: its program, launcher or engine files); nothing changed, it asks nothing.
    if mode.is_empty() && std::io::stdin().is_terminal() && engine().exists() {
        hand_over(Command::new(engine()).args(["trust-guards", "--ask"]));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parent_others_could_swap_is_named() {
        let stat = |bad: &'static str, as_bad: (u32, u32)| {
            move |d: &Path| match d.to_str() {
                Some("/a/b/new") => None,
                Some(d) if d == bad => Some(as_bad),
                _ => Some((0, 0o755)),
            }
        };
        let file = Path::new("/a/b/new/file");
        let check = |owners: &[u32], bad, as_bad| check_parents(file, owners, stat(bad, as_bad));
        assert_eq!(check(&[0], "", (0, 0)), None);
        assert_eq!(check(&[0, 501], "/a/b", (501, 0o755)), None);
        assert_eq!(
            check(&[0], "/a/b", (501, 0o755)).as_deref(),
            Some("/a/b is not owned by root or is writable by others")
        );
        for mode in [0o775, 0o757] {
            assert_eq!(
                check(&[0, 501], "/a", (0, mode)).as_deref(),
                Some("/a is not owned by you or root or is writable by others")
            );
        }
        assert!(check(&[0], "/", (0, 0o777)).is_some());
    }

    #[test]
    fn the_lock_is_roots_and_your_install_is_yours() {
        assert_eq!(owners(true, true, false, 0), Ok(Some(vec![0])));
        assert_eq!(owners(false, false, false, 501), Ok(Some(vec![0, 501])));
        assert!(owners(true, false, false, 501).is_err_and(|why| why.contains("needs sudo")));
        for testing in [false, true] {
            let refused = owners(false, true, testing, 0);
            assert!(refused.is_err_and(|why| why.contains("run it as yourself")));
        }
    }

    #[test]
    fn a_program_that_cannot_run_replaces_nothing() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("blockodile-put-{}", std::process::id()));
        fs::create_dir_all(&dir).map_err(at(&dir))?;
        let file = program_in(&dir);
        let mut writer = Writer {
            parents: Parents(None),
            before: BTreeMap::new(),
            done: vec![],
        };
        let works = b"#!/bin/sh\nexit 0\n";
        writer.put(&file, works, 0o755, Some(runs))?;
        let broken = writer.put(&file, b"#!/bin/sh\nexit 134\n", 0o755, Some(runs));
        assert!(broken.is_err_and(|why| why.contains("this program can't run from")));
        assert_eq!(fs::read(&file).ok().as_deref(), Some(&works[..]));
        let left = fs::read_dir(dir.join("lib")).map_err(at(&dir))?;
        assert_eq!(left.count(), 1);
        fs::remove_dir_all(&dir).map_err(at(&dir))
    }

    #[test]
    fn a_missing_or_failing_program_exits_2_from_the_hook() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("blockodile-launcher-{}", std::process::id()));
        fs::create_dir_all(dir.join("lib")).map_err(at(&dir))?;
        let script = dir.join("launcher");
        fs::write(&script, launcher_script(&dir, "fix it")).map_err(at(&script))?;
        let hook = |arg: &str| {
            let said = ask(
                Command::new("/bin/sh").arg(&script).arg(arg),
                b"",
                Duration::from_secs(5),
                1000,
            );
            said.map_or((None, String::new()), |s| (s.code, s.error()))
        };
        let missing = "blockodile: program missing. Run \"fix it\".\n";
        assert_eq!(hook("hook"), (Some(2), missing.into()));
        for (end, code) in [
            ("exit 0", 0),
            ("exit 1", 2),
            ("exit 101", 2),
            ("kill -9 $$", 2),
        ] {
            write_new(
                &program_in(&dir),
                format!("#!/bin/sh\n{end}\n").as_bytes(),
                0o755,
            )?;
            assert_eq!(hook("hook").0, Some(code), "{end}");
        }
        write_new(&program_in(&dir), b"#!/bin/sh\nexit 7\n", 0o755)?;
        assert_eq!(hook("status").0, Some(7));
        fs::remove_dir_all(&dir).map_err(at(&dir))
    }
}
