//! The skills Claude Code has installed on this Mac (#16), for a project's Review skills: the names a
//! review run is told to use. Read from Claude Code's own folders, never the network: a folder of
//! `~/.claude/skills` holding a `SKILL.md`, and for each plugin in `plugins/installed_plugins.json`
//! its `skills/<name>/SKILL.md` and `commands/<name>.md`, as `<plugin>:<name>`.

use std::collections::BTreeSet;
use std::path::Path;

/// A name autopilot.sh's `review_skills` takes: it reaches a prompt, never a command line.
pub fn named(s: &str) -> bool {
    let mut c = s.chars();
    s.len() <= 100
        && c.next().is_some_and(|f| f.is_ascii_alphanumeric())
        && c.all(|x| x.is_ascii_alphanumeric() || ":._-".contains(x))
}

/// The names under `dir`: its folders that hold a `SKILL.md` (`md` false), or its `.md` files. A
/// folder that isn't there has none; one that is there and can't be read is said (`unread`).
fn names(dir: &Path, md: bool, unread: &mut Option<String>) -> Vec<String> {
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                unread.get_or_insert(format!("{}: {e}", dir.display()));
            }
            return Vec::new();
        }
    };
    read.flatten()
        .filter_map(|e| {
            let p = e.path();
            let (is, name) = match md {
                true => (p.extension().is_some_and(|x| x == "md"), p.file_stem()),
                false => (p.join("SKILL.md").is_file(), p.file_name()),
            };
            name.filter(|_| is)?.to_str().map(String::from)
        })
        .collect()
}

/// Every installed skill under Claude Code's folder `home` (`~/.claude`), sorted, each once; and,
/// when a folder or the plugins' list is there but couldn't be read, why: the list is then not
/// all of them, which is not "no skill installed".
// shortcut: a plugin's skills go by the name before `@` in installed_plugins.json, which is its
// plugin.json's name for every plugin seen so far; read plugin.json if one differs.
pub fn installed(home: &Path) -> (Vec<String>, Option<String>) {
    let mut unread = None;
    let mut all: BTreeSet<String> =
        (names(&home.join("skills"), false, &mut unread).into_iter()).collect();
    let list = home.join("plugins/installed_plugins.json");
    let plugins = match std::fs::read_to_string(&list) {
        Ok(t) => match serde_json::from_str::<serde_json::Value>(&t) {
            Ok(v) => Some(v),
            Err(e) => {
                unread.get_or_insert(format!("{}: {e}", list.display()));
                None
            }
        },
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                unread.get_or_insert(format!("{}: {e}", list.display()));
            }
            None
        }
    };
    let plugins = plugins.as_ref().and_then(|v| v["plugins"].as_object());
    for (key, installs) in plugins.into_iter().flatten() {
        let plugin = key.split('@').next().unwrap_or_default();
        let paths =
            (installs.as_array().into_iter().flatten()).filter_map(|i| i["installPath"].as_str());
        for path in paths {
            let (skills, commands) = (
                names(&Path::new(path).join("skills"), false, &mut unread),
                names(&Path::new(path).join("commands"), true, &mut unread),
            );
            all.extend((skills.into_iter().chain(commands)).map(|n| format!("{plugin}:{n}")));
        }
    }
    (all.into_iter().filter(|n| named(n)).collect(), unread)
}

/// A project's Review skills as typed, for when the installed ones couldn't all be listed and so
/// can't be clicked: names separated by commas or blanks, joined by commas as `reviewSkillsByRepo`
/// keeps them. Each must be a skill's name by its shape: whether it is installed can't be told.
pub fn chosen(typed: &str) -> Result<String, String> {
    let names: Vec<&str> = (typed.split([',', ' ']))
        .map(|n| n.trim().trim_start_matches('/'))
        .filter(|n| !n.is_empty())
        .collect();
    match names.iter().find(|n| !named(n)) {
        Some(n) => Err(format!(
            "{n} isn't a skill's name: letters, digits, and : . _ - (plugin:skill)"
        )),
        None => Ok(names.join(",")),
    }
}

/// `list` (a project's chosen skills, comma-separated) with `name` taken out, or put in at its end.
pub fn toggled(list: &str, name: &str) -> String {
    let mut names: Vec<&str> = list.split(',').filter(|n| !n.is_empty()).collect();
    match names.iter().position(|n| *n == name) {
        Some(at) => {
            names.remove(at);
        }
        None => names.push(name),
    }
    names.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installed_skills_are_your_own_and_each_plugins_by_its_name() {
        // A scratch home: never the owner's ~/.claude.
        let home = std::env::temp_dir().join(format!("skills-{}", std::process::id()));
        let plugin = home.join("plugins/cache/market/toolkit/1.0.0");
        for d in [
            home.join("skills/tidy"),
            home.join("skills/no-skill-file"),
            home.join("skills/not a name"),
            plugin.join("skills/deep-review"),
            plugin.join("commands"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(home.join("skills/tidy/SKILL.md"), "x").unwrap();
        std::fs::write(home.join("skills/not a name/SKILL.md"), "x").unwrap();
        std::fs::write(plugin.join("skills/deep-review/SKILL.md"), "x").unwrap();
        std::fs::write(plugin.join("commands/review-pr.md"), "x").unwrap();
        std::fs::write(plugin.join("commands/notes.txt"), "x").unwrap();
        let list = serde_json::json!({"version": 2, "plugins": {
            "toolkit@market": [{"installPath": plugin}],
            "gone@market": [{"installPath": home.join("nowhere")}]}});
        std::fs::write(
            home.join("plugins/installed_plugins.json"),
            list.to_string(),
        )
        .unwrap();
        let (all, unread) = installed(&home);
        assert_eq!(
            all,
            ["tidy", "toolkit:deep-review", "toolkit:review-pr"],
            "a folder whose name couldn't reach a prompt isn't one"
        );
        assert_eq!(
            unread, None,
            "a plugin's folder that is gone is no skill, not a failure"
        );
        assert_eq!(
            installed(&home.join("none")),
            (Vec::new(), None),
            "no Claude Code: none, and nothing unread"
        );
        // A list that is there and can't be read is not "no skill installed".
        std::fs::write(
            home.join("plugins/installed_plugins.json"),
            "{\"plugins\": ",
        )
        .unwrap();
        let (some, unread) = installed(&home);
        assert_eq!(some, ["tidy"], "what could be read");
        assert!(
            unread.is_some_and(|why| why.contains("installed_plugins.json")),
            "and why the rest couldn't"
        );
        assert_eq!(
            chosen(" /tidy, toolkit:review-pr "),
            Ok("tidy,toolkit:review-pr".into())
        );
        assert_eq!(chosen(""), Ok(String::new()), "none of its own");
        assert!(chosen("tidy,--model").is_err(), "not a skill's name");
        assert_eq!(
            toggled("tidy", "toolkit:review-pr"),
            "tidy,toolkit:review-pr"
        );
        assert_eq!(
            toggled("tidy,toolkit:review-pr", "tidy"),
            "toolkit:review-pr"
        );
        assert_eq!(toggled("", "tidy"), "tidy");
        assert!(named("toolkit:review-pr") && !named("--model") && !named("a b") && !named(""));
        // As long as autopilot.sh's review_skills and its settings take: 100 characters.
        assert!(named(&"a".repeat(100)) && !named(&"a".repeat(101)));
        std::fs::remove_dir_all(&home).ok();
    }
}
