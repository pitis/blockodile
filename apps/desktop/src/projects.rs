//! Projects as blockodile.dev documents them (/docs/keyboard/sessions): "Closing the last terminal in
//! a project does not remove the project. herdr deletes the workspace, but blockodile keeps the
//! sidebar row, moved to the bottom of the list (the folder and name are saved on this Mac). The row
//! shows zero sessions; + … recreates the workspace in that folder." Herdr's snapshot gives a
//! project no folder (a pane's `cwd` follows its `cd`), so `projects.json`, beside `layouts.json`,
//! keeps each one's: the folder it was opened in here, else the first one seen.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Projects {
    /// Each project herdr has, by workspace id.
    #[serde(default)]
    pub folders: BTreeMap<String, Project>,
    /// The projects herdr dropped, in the order it dropped them: the sidebar's last rows.
    #[serde(default)]
    pub kept: Vec<Project>,
    /// The tickets taken off the list (Remove from list, #151), by item id, each with what its
    /// record said then (`model::hide_stamp`): the window's own, the tracker keeps them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Project {
    pub label: String,
    pub folder: String,
}

/// A project in a herdr snapshot: its workspace id, label, and its first session's folder.
pub struct Live<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub cwd: Option<&'a str>,
}

/// Where a project's saved folder went, read from where its shells are now: a shell's folder follows
/// its folder when that is moved, or put in the Trash by Finder (the owner's `ux-review-toolkit`,
/// 2026-11-09: its panes' folder became `~/.Trash/ux-review-toolkit`).
#[derive(Clone, Debug, PartialEq)]
pub enum Gone {
    /// In `~/.Trash`: deleted in Finder.
    Trash,
    /// Moved to this folder.
    Moved(String),
    /// Its shells' folders are all gone too: deleted outright (`rm -rf`).
    Deleted,
    /// No shell in a folder of its name, and not all of theirs gone: renamed, or never in it; a kept
    /// project has no shells. Not proof it's deleted.
    NotFound,
    /// On a drive (`/Volumes/<name>`) that isn't there: nothing to do but plug it in.
    Unplugged,
}

/// `folder` gone (`there` says what is), told by its shells' folders `cwds`: the folder of its name
/// each is in now, the first found, in `home`'s Trash or elsewhere.
pub fn gone(
    folder: &str,
    cwds: &[&str],
    home: &str,
    there: impl Fn(&Path) -> bool,
) -> Option<Gone> {
    let path = Path::new(folder);
    if there(path) {
        return None;
    }
    // A Trash: the user's, or a drive's own (`/Volumes/<drive>/.Trashes/<uid>`).
    let trash = |p: &Path| {
        p.starts_with(Path::new(home).join(".Trash"))
            || (p.strip_prefix("/Volumes").ok()).is_some_and(|r| {
                r.components()
                    .nth(1)
                    .is_some_and(|c| c.as_os_str() == ".Trashes")
            })
    };
    let name = path.file_name()?;
    // The outermost: a project can hold a folder of its own name (`pkg/pkg`).
    let now = cwds.iter().find_map(|c| {
        (Path::new(c).ancestors())
            .filter(|a| a.file_name() == Some(name) && there(a))
            .last()
    });
    let drive = path
        .strip_prefix("/Volumes")
        .ok()
        .and_then(|r| r.components().next());
    let cwd_there = |c: &&str| there(Path::new(c));
    Some(match now {
        Some(p) if trash(p) => Gone::Trash,
        Some(p) => Gone::Moved(p.display().to_string()),
        // Renamed by Finder (`ux 10.22.33`: the Trash had one of its name), a shell still in it.
        None if cwds.iter().any(|c| trash(Path::new(c)) && cwd_there(c)) => Gone::Trash,
        None if drive.is_some_and(|d| !there(&Path::new("/Volumes").join(d))) => Gone::Unplugged,
        None if !cwds.is_empty() && !cwds.iter().any(cwd_there) => Gone::Deleted,
        None => Gone::NotFound,
    })
}

/// The saved projects (none yet without the file) and what went wrong reading them: a file that can't
/// be read is moved aside first, as `layouts.json` is.
pub fn read(path: &Path) -> (Projects, Option<String>) {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Projects::default(), None),
        Err(e) => e.to_string(),
        Ok(json) => match Projects::from_json(&json) {
            Ok(p) => return (p, None),
            Err(e) => e,
        },
    };
    let aside = crate::layouts::set_aside(path);
    (
        Projects::default(),
        Some(format!("Saved projects: {why}; {aside}")),
    )
}

impl Projects {
    /// Reads `projects.json`.
    pub fn from_json(json: &str) -> Result<Projects, String> {
        serde_json::from_str(json).map_err(|e| format!("projects.json isn't valid ({e})"))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("projects serialize") + "\n"
    }

    /// A snapshot's projects: one gone from it since the last is kept, a new one gets its folder,
    /// and a kept row goes when Herdr has that project again (its name and folder: two projects can
    /// share a folder). Herdr hands an id out again after a restart (0.9.5): a known id with another
    /// name, whose session isn't in the old folder, is a new project, and the old one is kept.
    pub fn seen(&mut self, live: &[Live]) {
        let gone: Vec<String> = (self.folders.keys())
            .filter(|id| !live.iter().any(|l| l.id == id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            if let Some(p) = self.folders.remove(&id) {
                self.keep(p);
            }
        }
        for l in live {
            let reused = self.folders.get(l.id).is_some_and(|p| {
                p.label != l.label && l.cwd.is_some_and(|c| !Path::new(c).starts_with(&p.folder))
            });
            if reused && let Some(old) = self.folders.remove(l.id) {
                self.keep(old);
            }
            match self.folders.get_mut(l.id) {
                Some(p) => p.label = l.label.to_string(),
                None => {
                    if let Some(cwd) = l.cwd {
                        let (label, folder) = (l.label.to_string(), cwd.to_string());
                        self.folders
                            .insert(l.id.to_string(), Project { label, folder });
                    }
                }
            }
        }
        let open: Vec<Project> = self.folders.values().cloned().collect();
        self.kept.retain(|k| !open.contains(k));
    }

    fn keep(&mut self, p: Project) {
        if !self.kept.contains(&p) {
            self.kept.push(p);
        }
    }

    /// A project this window opened (New project, or a kept row's +): its folder is the one picked.
    pub fn opened(&mut self, id: &str, p: Project) {
        self.kept.retain(|k| *k != p);
        self.folders.insert(id.into(), p);
    }

    /// Remove project: … (the docs: "when you want the row gone for good").
    pub fn remove(&mut self, p: &Project) {
        self.kept.retain(|k| k != p);
    }

    /// The projects' folders that are gone (`gone`), by folder. Every live project saved there lends
    /// its `shells` (its workspace id and its panes' folders): two projects can share a folder, and a
    /// kept one has no shells, so one verdict per folder, from all of them.
    pub fn gone_folders(
        &self,
        shells: &[(&str, Vec<&str>)],
        home: &str,
        there: impl Fn(&Path) -> bool,
    ) -> BTreeMap<String, Gone> {
        let mut cwds: BTreeMap<&str, Vec<&str>> = (self.kept.iter())
            .map(|k| (k.folder.as_str(), Vec::new()))
            .collect();
        for (w, c) in shells {
            if let Some(f) = self.folder(w) {
                cwds.entry(f).or_default().extend(c);
            }
        }
        (cwds.into_iter())
            .filter_map(|(f, c)| Some((f.to_string(), gone(f, &c, home, &there)?)))
            .collect()
    }

    /// Workspace `id`'s folder, if it is known.
    pub fn folder(&self, id: &str) -> Option<&str> {
        self.folders.get(id).map(|p| p.folder.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live<'a>(id: &'a str, label: &'a str, cwd: &'a str) -> Live<'a> {
        Live {
            id,
            label,
            cwd: Some(cwd),
        }
    }

    fn project(label: &str, folder: &str) -> Project {
        Project {
            label: label.into(),
            folder: folder.into(),
        }
    }

    #[test]
    fn a_gone_folder_is_in_the_trash_moved_or_deleted_by_where_its_shells_are_now() {
        // What's there: the Trash's copy, a moved one, and other folders.
        let there = |p: &Path| {
            [
                "/u/.Trash/ux",
                "/u/.Trash/ux/src",
                "/u/work/ux",
                "/u/work/ux/app",
                "/u/dev/api",
                "/u/other",
            ]
            .contains(&p.to_str().unwrap())
        };
        let gone = |folder: &str, cwds: &[&str]| gone(folder, cwds, "/u", there);
        assert_eq!(gone("/u/dev/api", &["/u/dev/api"]), None, "still there");
        assert_eq!(
            gone("/u/dev/ux", &["/u/.Trash/ux"]),
            Some(Gone::Trash),
            "deleted in Finder"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/.Trash/ux/src"]),
            Some(Gone::Trash),
            "a shell in a folder of it"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/work/ux/app"]),
            Some(Gone::Moved("/u/work/ux".into())),
            "the folder of its name a shell is in"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/dev/ux"]),
            Some(Gone::Deleted),
            "rm -rf: its shells' folder is gone too"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/other"]),
            Some(Gone::NotFound),
            "a shell elsewhere, there: renamed, or never in it; no proof it's deleted"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/dev/ux", "/u/other"]),
            Some(Gone::NotFound),
            "deleted only when none of its shells' folders is there"
        );
        assert_eq!(
            gone("/u/dev/ux", &[]),
            Some(Gone::NotFound),
            "a kept project has no shells"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/other", "/u/.Trash/ux"]),
            Some(Gone::Trash),
            "any of its shells"
        );
    }

    #[test]
    fn a_gone_folder_is_its_outermost_namesake_in_the_trash_however_deep_or_on_a_drive_unplugged() {
        let there = |p: &Path| {
            [
                "/u/work/site",
                "/u/work/site/site",
                "/u/.Trash/dev/ux",
                "/u/.Trash/dev/ux/src",
                "/u/.Trash/ux 10.22.33",
                "/Volumes/Here",
                "/Volumes/Here/.Trashes/501/proj",
                "/Volumes/Backup",
                "/Volumes/Backup/proj",
            ]
            .contains(&p.to_str().unwrap())
        };
        let gone = |folder: &str, cwds: &[&str]| gone(folder, cwds, "/u", there);
        assert_eq!(
            gone("/u/dev/site", &["/u/work/site/site"]),
            Some(Gone::Moved("/u/work/site".into())),
            "a project holding a folder of its own name (pkg/pkg) moved whole"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/.Trash/dev/ux/src"]),
            Some(Gone::Trash),
            "its parent put in the Trash"
        );
        assert_eq!(
            gone("/Volumes/Gone/proj", &["/Volumes/Gone/proj"]),
            Some(Gone::Unplugged),
            "on a drive that isn't there"
        );
        assert_eq!(
            gone("/Volumes/Here/proj", &[]),
            Some(Gone::NotFound),
            "on a drive that is"
        );
        assert_eq!(
            gone("/u/dev/ux", &["/u/.Trash/ux 10.22.33"]),
            Some(Gone::Trash),
            "renamed by Finder: the Trash had one of its name"
        );
        assert_eq!(
            gone("/Volumes/Here/proj", &["/Volumes/Here/.Trashes/501/proj"]),
            Some(Gone::Trash),
            "a drive's own Trash"
        );
        assert_eq!(
            gone("/Volumes/Drive/proj", &["/Volumes/Backup/proj"]),
            Some(Gone::Moved("/Volumes/Backup/proj".into())),
            "a drive renamed: its shells say where"
        );
    }

    #[test]
    fn a_folder_two_projects_share_is_told_by_all_their_shells() {
        let there = |p: &Path| ["/u/work/api"].contains(&p.to_str().unwrap());
        let mut p = Projects::default();
        p.seen(&[
            live("w1", "api", "/u/src/api"),
            live("w2", "review", "/u/src/api"),
        ]);
        p.seen(&[live("w2", "review", "/u/src/api")]);
        assert_eq!(p.kept, vec![project("api", "/u/src/api")]);
        let shells = [("w2", vec!["/u/work/api"])];
        let gone = p.gone_folders(&shells, "/u", there);
        assert_eq!(
            gone.get("/u/src/api"),
            Some(&Gone::Moved("/u/work/api".into())),
            "a kept project there, with no shells, doesn't make it deleted"
        );
        p.seen(&[
            live("w2", "review", "/u/src/api"),
            live("w3", "docs", "/u/src/api"),
        ]);
        let shells = [("w3", vec!["/u/elsewhere"]), ("w2", vec!["/u/work/api"])];
        assert_eq!(
            p.gone_folders(&shells, "/u", there).get("/u/src/api"),
            Some(&Gone::Moved("/u/work/api".into())),
            "nor one whose shells are elsewhere"
        );
        assert!(p.gone_folders(&[], "/u", |_| true).is_empty(), "all there");
    }

    #[test]
    fn a_project_herdr_drops_is_kept_with_its_folder_until_it_opens_again_or_is_removed() {
        let mut p = Projects::default();
        p.seen(&[live("w1", "api", "/src/api"), live("w2", "web", "/src/web")]);
        // The first folder seen stays: a later `cd` in its session doesn't move the project.
        p.seen(&[
            live("w1", "api", "/src/api/sub"),
            live("w2", "web", "/src/web"),
        ]);
        assert_eq!(p.folder("w1"), Some("/src/api"));
        p.seen(&[live("w2", "web", "/src/web")]);
        let api = project("api", "/src/api");
        assert_eq!(p.kept, vec![api.clone()], "its last terminal closed");
        p.seen(&[live("w2", "web", "/src/web")]);
        assert_eq!(p.kept.len(), 1, "kept once");
        p.opened("w3", api.clone());
        assert!(p.kept.is_empty(), "+ opened it again");
        p.seen(&[live("w2", "web", "/src/web")]);
        assert_eq!(p.kept, vec![api.clone()], "and dropped again");
        p.seen(&[live("w2", "web", "/src/web"), live("w9", "api", "/src/api")]);
        assert!(
            p.kept.is_empty(),
            "made again, same name and folder (Herdr's own TUI)"
        );
        p.seen(&[live("w2", "web", "/src/web")]);
        p.remove(&api);
        assert!(p.kept.is_empty(), "removed for good");
    }

    #[test]
    fn two_projects_in_one_folder_are_kept_and_removed_apart() {
        let mut p = Projects::default();
        p.seen(&[
            live("w1", "api", "/src/api"),
            live("w2", "review", "/src/api"),
        ]);
        p.seen(&[live("w2", "review", "/src/api")]);
        let (api, review) = (project("api", "/src/api"), project("review", "/src/api"));
        assert_eq!(
            p.kept,
            vec![api.clone()],
            "review still open doesn't hide api's row"
        );
        p.seen(&[]);
        assert_eq!(p.kept, vec![api.clone(), review.clone()]);
        p.remove(&api);
        assert_eq!(p.kept, vec![review.clone()], "removing api leaves review");
        p.opened("w5", review);
        assert!(p.kept.is_empty());
    }

    #[test]
    fn an_id_herdr_hands_out_again_is_a_new_project_and_the_old_one_is_kept() {
        let mut p = Projects::default();
        p.seen(&[live("w3", "api", "/src/api")]);
        // A rename in its folder is the same project.
        p.seen(&[live("w3", "backend", "/src/api/sub")]);
        assert_eq!((p.folder("w3"), p.kept.len()), (Some("/src/api"), 0));
        // After a restart w3 is another project, elsewhere.
        p.seen(&[live("w3", "notes", "/src/notes")]);
        assert_eq!(p.kept, vec![project("backend", "/src/api")]);
        assert_eq!(p.folder("w3"), Some("/src/notes"));
    }

    #[test]
    fn a_rename_follows_and_projects_json_reads_back() {
        let mut p = Projects::default();
        p.opened("w1", project("api", "/src/api"));
        p.seen(&[live("w1", "backend", "/src/api")]);
        assert_eq!(p.folders["w1"].label, "backend");
        p.seen(&[]);
        assert_eq!(Projects::from_json(&p.to_json()), Ok(p.clone()));
        assert_eq!(Projects::from_json("{}"), Ok(Projects::default()));
        // Tickets taken off the list stay off across a restart; a file with none says nothing of them.
        let mut p = Projects::default();
        assert!(!p.to_json().contains("hidden"));
        p.hidden.insert("acme-web-4".into(), "failed  ".into());
        assert_eq!(Projects::from_json(&p.to_json()), Ok(p));
        assert!(Projects::from_json("[").is_err());
    }

    #[test]
    fn a_broken_projects_json_is_set_aside_not_replaced() {
        let dir = std::env::temp_dir().join(format!("bk-projects-{}", std::process::id()));
        let path = dir.join("projects.json");
        assert_eq!(
            read(&path),
            (Projects::default(), None),
            "nothing saved yet"
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{").unwrap();
        let (p, why) = read(&path);
        assert_eq!(p, Projects::default());
        assert!(why.is_some_and(|w| w.contains("kept as")));
        assert_eq!(
            std::fs::read_to_string(path.with_extension("json.unreadable")).unwrap(),
            "{"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
