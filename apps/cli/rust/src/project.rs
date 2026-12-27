//! What a project keeps in `.blockodile/`: its settings' shape and its processes.

use crate::js::{self, re};
use crate::json::Shape;

/// Files, folders or patterns as git reads them: inside the repository, without its pathspec magic.
pub fn is_project_path(path: &str) -> bool {
    js::len(path) <= 200 && re!(r"^(?!(.*\/)?\.\.(\/|$))[^:\s/,][^,\p{Cc}]*$", "u").test(path)
}

/// `.blockodile/config.json`. A key it doesn't know is an error, not a setting dropped.
pub fn config() -> Shape {
    let agent = || Shape::OneOf(&["claude", "codex"]);
    let paths = || {
        let path = Shape::Like(is_project_path, "a path inside the repository");
        Shape::List(Box::new(path), 0, 50)
    };
    let command =
        |only: &'static [&'static str]| Shape::Only(vec![("command", true, Shape::OneOf(only))]);
    let skill = |s: &str| re!(r"^[A-Za-z0-9][A-Za-z0-9:._-]{0,99}$").test(s);
    Shape::Only(vec![
        (
            "providers",
            false,
            Shape::Only(
                [
                    "planning",
                    "implementation",
                    "fixing",
                    "wiki",
                    "processes",
                    "automations",
                    "chat",
                ]
                .map(|key| (key, false, agent()))
                .into(),
            ),
        ),
        ("providerFallback", false, Shape::Bool),
        (
            "review",
            false,
            Shape::Only(vec![
                ("enabled", false, Shape::Bool),
                (
                    "provider",
                    false,
                    Shape::OneOf(&["claude", "codex", "both"]),
                ),
                ("claude", false, command(&["/pr-review-toolkit:review-pr"])),
                ("codex", false, command(&["/review"])),
                (
                    "skills",
                    false,
                    Shape::List(Box::new(Shape::Like(skill, "a skill's name")), 0, 20),
                ),
                ("maxFixRounds", false, Shape::Whole(0, 10)),
                ("minimumPriority", false, Shape::OneOf(&["P0", "P1", "P2"])),
            ]),
        ),
        (
            "wiki",
            false,
            Shape::Only(vec![
                ("enabled", false, Shape::Bool),
                ("updateOnPullRequest", false, Shape::Bool),
            ]),
        ),
        (
            "pullRequest",
            false,
            Shape::Only(vec![
                ("screenshots", false, Shape::OneOf(&["ui-changes", "never"])),
                ("requireHumanMerge", false, Shape::True),
                (
                    "required",
                    false,
                    Shape::Only(vec![
                        ("review", false, Shape::Bool),
                        ("screenshots", false, paths()),
                        ("wiki", false, paths()),
                    ]),
                ),
            ]),
        ),
    ])
}

pub const PROCESSES: [(&str, &str); 6] = [
    (
        "development",
        "Start from the current default branch in an isolated worktree. Reproduce the issue first and keep unrelated edits out of the change.",
    ),
    (
        "pull-request",
        "Describe the change, why it is needed and what you verified. Link the ticket. Include before and after screenshots for visible changes.",
    ),
    (
        "review",
        "Trace callers and check for regressions and missing tests. Give the file, line, failure case and priority for each finding. Verify each finding before reporting it.",
    ),
    (
        "testing",
        "Run the relevant format, lint, type and test checks. Include a regression test for fixes. Report checks that could not run.",
    ),
    (
        "release",
        "A human approves merging and publishing. Record the version, deployment steps, verification and rollback procedure.",
    ),
    (
        "documentation",
        "Keep the project wiki, its index and log current in the same pull request. Link claims to their source files.",
    ),
];

pub fn process_path(name: &str) -> String {
    format!("processes/{name}.md")
}
