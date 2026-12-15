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

/// The names under `dir`: its folders that hold a `SKILL.md` (`md` false), or its `.md` files.
fn names(dir: &Path, md: bool) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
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

/// Every installed skill under Claude Code's folder `home` (`~/.claude`), sorted, each once.
// shortcut: a plugin's skills go by the name before `@` in installed_plugins.json, which is its
// plugin.json's name for every plugin seen so far; read plugin.json if one differs.
pub fn installed(home: &Path) -> Vec<String> {
    let mut all: BTreeSet<String> = names(&home.join("skills"), false).into_iter().collect();
    let plugins = std::fs::read_to_string(home.join("plugins/installed_plugins.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let plugins = plugins.as_ref().and_then(|v| v["plugins"].as_object());
    for (key, installs) in plugins.into_iter().flatten() {
        let plugin = key.split('@').next().unwrap_or_default();
        let paths =
            (installs.as_array().into_iter().flatten()).filter_map(|i| i["installPath"].as_str());
        for path in paths {
            let (skills, commands) = (
                names(&Path::new(path).join("skills"), false),
                names(&Path::new(path).join("commands"), true),
            );
            all.extend((skills.into_iter().chain(commands)).map(|n| format!("{plugin}:{n}")));
        }
    }
    all.into_iter().filter(|n| named(n)).collect()
}

/// A project's Review skills as typed, checked against what is installed: names separated by
/// commas or blanks, joined by commas as `reviewSkillsByRepo` keeps them. An unknown one is named.
pub fn chosen(typed: &str, installed: &[String]) -> Result<String, String> {
    let names: Vec<&str> = (typed.split([',', ' ']))
        .map(|n| n.trim().trim_start_matches('/'))
        .filter(|n| !n.is_empty())
        .collect();
    match names.iter().find(|n| !installed.iter().any(|i| i == *n)) {
        Some(n) => Err(format!(
            "No skill named {n} is installed on this Mac: pick from the list below"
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
            plugin.join("skills/deep-review"),
            plugin.join("commands"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(home.join("skills/tidy/SKILL.md"), "x").unwrap();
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
        let all = installed(&home);
        assert_eq!(all, ["tidy", "toolkit:deep-review", "toolkit:review-pr"]);
        assert_eq!(
            installed(&home.join("none")),
            Vec::<String>::new(),
            "no Claude Code"
        );
        assert_eq!(
            chosen(" /tidy, toolkit:review-pr ", &all),
            Ok("tidy,toolkit:review-pr".into())
        );
        assert_eq!(chosen("", &all), Ok(String::new()), "none of its own");
        assert!(chosen("tidy,--model", &all).is_err(), "not one of them");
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
        std::fs::remove_dir_all(&home).ok();
    }
}
