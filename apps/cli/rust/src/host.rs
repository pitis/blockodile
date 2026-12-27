//! Chrome's native messaging host: one request in, one reply out, for the extension's popup and badge.
//! What a request may be is also written in core's `extension.ts`, for the extension's side.

use crate::js::{self, re};
use crate::json::{array_of, parse_json, str_of, stringify, text_of, whole};
use crate::places::{engine, launcher};
use crate::run::{Broken, MOST, Said, ask, err};
use crate::time;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::process::Command;
use std::thread;
use std::time::Duration;

/// What the extension may send: a request is a few hundred bytes.
const MAX_IN: usize = 64 * 1024;
/// Chrome drops a native host's message over 1 MiB.
const MAX_OUT: usize = 1024 * 1024;
const STATE_TIMEOUT: u64 = 15;
const ACT_TIMEOUT: u64 = 30;
/// `approve` and `retry` on a flagged item wait on a dialog that gives up after 120 s.
const DIALOG_TIMEOUT: u64 = 130;
/// What reads the trackers: `refresh` (before it detaches the rest), `board`'s `board all` and its
/// `json`, and Queue's `run <link>`; and `resume`, which hands off to Herdr.
const SLOW_TIMEOUT: u64 = 300;
const KEEP_FINISHED: usize = 50;
const MAX_FINISHED: usize = 200;
const MAX_NOTE: usize = 500;
const MAX_TITLE: usize = 200;
const MAX_LINE: usize = 200;

const ITEM_KEYS: [&str; 22] = [
    "id", "kind", "status", "key", "title", "url", "note", "wait", "queued", "manual", "finished",
    "repo", "number", "rank", "prs", "session", "cost", "doing", "steps", "step", "started",
    "limit",
];

type Reply = Result<Value, String>;

/// Runs the engine with an argv, for so many seconds.
pub type Engine<'e> = &'e (dyn Fn(&[&str], u64) -> Result<Said, Broken> + Sync);

/// Chrome's framing: a 4-byte little-endian length, then that many bytes of UTF-8 JSON.
fn read_message(mut from: impl Read) -> Result<Value, String> {
    let ended = |_| "The message ended early".to_string();
    let mut head = [0; 4];
    from.read_exact(&mut head).map_err(ended)?;
    let length = u32::from_le_bytes(head) as usize;
    if length > MAX_IN {
        return Err(format!("Message of {length} bytes is over {MAX_IN}"));
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).map_err(ended)?;
    parse_json(&String::from_utf8_lossy(&body)).ok_or_else(|| "The message isn't JSON".into())
}

/// None: too large for Chrome.
fn encode(reply: &Value) -> Option<Vec<u8>> {
    let body = stringify(reply).into_bytes();
    let length = u32::try_from(body.len()).ok()?;
    (body.len() <= MAX_OUT).then(|| [&length.to_le_bytes(), body.as_slice()].concat())
}

fn framed(reply: Reply) -> Value {
    match reply {
        Ok(data) => json!({"ok": true, "data": data}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}

/// `data`, or `why` when it is more than one message holds.
fn if_it_fits(data: Value, why: &str) -> Reply {
    let reply = framed(Ok(data));
    match (encode(&reply), reply) {
        (Some(_), Value::Object(mut o)) => Ok(o.remove("data").unwrap_or_default()),
        _ => Err(why.into()),
    }
}

/// What a request asks of the engine: its argv, how long it may take, and what its answer is for.
enum Request {
    State,
    Board,
    Herdr,
    /// `link`: the engine asks each tracker in turn, a line each.
    Act {
        argv: Vec<String>,
        time: u64,
        link: bool,
    },
}

/// None: anything but the requests the extension makes, refused before it reaches the engine.
fn request(raw: &Value) -> Option<Request> {
    let o = raw.as_object()?;
    let only = |keys: &[&str]| o.keys().all(|k| keys.contains(&k.as_str()));
    let text = |key: &str| o.get(key).and_then(Value::as_str);
    let id = || {
        // Safe as a command argument: it can't start with `-` or climb a path.
        text("id").filter(|id| re!(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,199}$").test(id))
    };
    match text("type")? {
        "state" => return only(&["type"]).then_some(Request::State),
        "board" => return only(&["type"]).then_some(Request::Board),
        "act" => {}
        _ => return None,
    }
    let act = |argv: &[&str], time: u64, link: bool| {
        Some(Request::Act {
            argv: argv.iter().map(ToString::to_string).collect(),
            time,
            link,
        })
    };
    let action = text("action")?;
    match action {
        // The link is one argument of an argv, never a shell's; `run` reads the tracker to know it.
        "queue" => {
            let url = text("url").filter(|url| {
                js::len(url) <= 2000 && re!(r"^https:\/\/[^\s\p{Cc}]+$", "u").test(url)
            })?;
            only(&["type", "action", "url"]).then_some(())?;
            act(&["run", url], SLOW_TIMEOUT, true)
        }
        "order" => {
            only(&["type", "action", "id", "to", "places"]).then_some(())?;
            let to = text("to").filter(|to| ["up", "down"].contains(to))?;
            let places = match o.get("places") {
                None => 1,
                Some(n) => whole(n).filter(|n| (1..=999).contains(n))?,
            };
            act(
                &["order", id()?, to, &places.to_string()],
                ACT_TIMEOUT,
                false,
            )
        }
        "approve" | "continue" | "retry" | "skip" | "run" | "unpause" | "pause" => {
            only(&["type", "action", "id"]).then_some(())?;
            let asks = matches!(action, "approve" | "retry");
            let time = if asks { DIALOG_TIMEOUT } else { ACT_TIMEOUT };
            act(&[action, id()?], time, false)
        }
        _ => {
            only(&["type", "action"]).then_some(())?;
            match action {
                "window" => Some(Request::Herdr),
                "stop" => act(&["pause"], ACT_TIMEOUT, false),
                "start" => act(&["resume"], SLOW_TIMEOUT, false),
                "refresh" => act(&["refresh"], SLOW_TIMEOUT, false),
                _ => None,
            }
        }
    }
}

fn is_finished(item: &Value) -> bool {
    matches!(str_of(item, "status"), "done" | "cancelled" | "skipped")
}

/// What the panel needs from the engine's snapshot, small enough for one message: every unfinished item,
/// and of the finished ones (newest first) every one finished today plus the 50 newest, 200 at most.
fn slim_state(snapshot: &Value, today: &str) -> Option<Value> {
    let items = snapshot.get("items")?.as_array()?;
    if !items.iter().all(Value::is_object) {
        return None;
    }
    let at = |i: usize| time::parse(str_of(&items[i], "finished"));
    let mut finished: Vec<usize> = (0..items.len())
        .filter(|&i| is_finished(&items[i]))
        .collect();
    finished.sort_by_key(|&i| std::cmp::Reverse(at(i).unwrap_or(0)));
    let (now, before): (Vec<usize>, Vec<usize>) = finished
        .into_iter()
        .partition(|&i| at(i).is_some_and(|t| time::day(t) == today));
    let kept: HashSet<usize> = now
        .into_iter()
        .chain(before.into_iter().take(KEEP_FINISHED))
        .take(MAX_FINISHED)
        .collect();
    let slim = |item: &Value| -> Value {
        let mut out: Map<String, Value> = ITEM_KEYS
            .iter()
            .filter_map(|k| Some(((*k).into(), item.get(k)?.clone())))
            .collect();
        if let Some(note) = item.get("note").and_then(Value::as_str) {
            out.insert("note".into(), js::first(note, MAX_NOTE).into());
        }
        out.into()
    };
    let items: Vec<Value> = items
        .iter()
        .enumerate()
        .filter(|(i, item)| !is_finished(item) || kept.contains(i))
        .map(|(_, item)| slim(item))
        .collect();
    let guards = snapshot.get("guards").unwrap_or(&Value::Null);
    let mine = snapshot.get("mine").filter(|m| !m.is_null());
    Some(json!({
        "paused": snapshot.get("paused") == Some(&Value::Bool(true)),
        "nextTick": text_of(snapshot, "nextTick"),
        "items": items,
        "mine": mine.cloned().unwrap_or_else(|| json!([])),
        "mineAt": text_of(snapshot, "mineAt"),
        "mineFailed": text_of(snapshot, "mineFailed"),
        "guardsWaiting": guards.get("fresh") == Some(&Value::Bool(true))
            || !array_of(guards, "changed").is_empty(),
    }))
}

/// What the Projects tab needs: the repos the agent works in (`json`'s, in its order) with where their
/// tickets come from, `board all`'s open tickets with the fields the popup shows, and why a tracker
/// couldn't be read (`failed`) while the others answered. None: `snapshot` isn't the agent's state.
fn slim_board(snapshot: &Value, board: &[Value], failed: Vec<String>) -> Option<Value> {
    let optional = |key: &str| match snapshot.get(key) {
        None => Some(""),
        Some(v) => v.as_str(),
    };
    let repos = snapshot.get("repos")?.as_str()?;
    let (tracker, by_repo) = (optional("tracker")?, optional("trackerByRepo")?);
    let own: Vec<(&str, &str)> = js::words(by_repo)
        .filter_map(|p| p.split_once('='))
        .collect();
    // Every item the agent has, finished ones too (the popup keeps only the newest): a ticket it ran gets
    // no Queue, as the window's `board_waiting`. An unfinished item's status wins.
    let mut held: HashMap<&str, (&str, bool)> = HashMap::new();
    for item in snapshot.get("items")?.as_array()? {
        let status = item.get("status")?.as_str()?;
        let key = match item.get("key") {
            None | Some(Value::Null) => "",
            Some(key) => key.as_str()?,
        };
        let done = is_finished(item);
        if !key.is_empty() && held.get(key).is_none_or(|(_, was_done)| *was_done && !done) {
            held.insert(key, (status, done));
        }
    }
    let projects: Vec<Value> = js::unique(js::words(repos))
        .iter()
        .map(|repo| {
            // Autopilot goes by a repo's first entry, whatever its letter case.
            let mine = own.iter().find(|(r, _)| js::lower(r) == js::lower(repo));
            json!({
                "repo": &**repo,
                "tracker": mine.map_or(tracker, |(_, t)| t),
                "own": mine.is_some(),
            })
        })
        .collect();
    let tickets: Vec<Value> = board
        .iter()
        .filter(|t| t.get("done") != Some(&Value::Bool(true)) && !str_of(t, "key").is_empty())
        .map(|t| {
            let key = str_of(t, "key");
            json!({
                "key": key,
                "title": js::first(str_of(t, "title"), MAX_TITLE),
                "url": str_of(t, "url"),
                "status": str_of(t, "status"),
                "ready": t.get("ready") == Some(&Value::Bool(true)),
                "mine": t.get("mine").and_then(Value::as_bool),
                "repo": Some(str_of(t, "repo")).filter(|r| !r.is_empty()),
                "held": held.get(key).map(|(status, _)| status),
            })
        })
        .collect();
    Some(json!({"projects": projects, "tickets": tickets, "failed": failed}))
}

fn first_line(text: &str) -> String {
    js::first(js::trim(text.split('\n').next().unwrap_or("")), MAX_LINE)
}

/// Each line that says something, a few at most: one per tracker that `run` or `board all` asked.
fn lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|l| js::first(js::trim(l), MAX_LINE))
        .filter(|l| !l.is_empty())
        .take(5)
        .collect()
}

/// The engine's reason: it prints a refusal on stdout or stderr.
fn reason(said: &Said) -> String {
    let told = first_line(&said.text());
    if told.is_empty() {
        first_line(&said.error())
    } else {
        told
    }
}

/// `exit 3`, when there is no better reason.
fn or_exit(why: String, said: &Said, before: &str) -> String {
    match (why.is_empty(), before.strip_suffix(": ")) {
        (false, _) => format!("{before}{why}"),
        (true, Some(before)) => format!("{before} (exit {})", said.code.unwrap_or(1)),
        (true, None) => format!("Autopilot refused (exit {})", said.code.unwrap_or(1)),
    }
}

fn no_answer(why: &Broken, time: u64) -> String {
    match why {
        Broken::TimedOut => format!("Autopilot didn't answer in {time} s"),
        why => format!("Autopilot didn't answer: {}", first_line(&why.to_string())),
    }
}

/// `board all` and `json` at once: the board reads every tracker, as `refresh` does.
fn read_board(engine: Engine) -> Reply {
    const FAILED: &str = "Couldn't read your boards: ";
    let (board, state) = thread::scope(|s| {
        let board = s.spawn(|| engine(&["board", "all"], SLOW_TIMEOUT));
        let state = engine(&["json"], SLOW_TIMEOUT);
        (board.join().unwrap_or(Err(Broken::TimedOut)), state)
    });
    let board = board.map_err(|e| no_answer(&e, SLOW_TIMEOUT))?;
    let state = state.map_err(|e| no_answer(&e, SLOW_TIMEOUT))?;
    let asked = lines(&board.error());
    if !board.ok() {
        // None answered: every tracker's reason (one line each), not only the first.
        let why = if asked.is_empty() {
            reason(&board)
        } else {
            asked.join("\n")
        };
        return Err(or_exit(why, &board, FAILED));
    }
    if !state.ok() {
        return Err(or_exit(reason(&state), &state, FAILED));
    }
    let parse = |said: &Said, name: &str| {
        let text = said.text();
        if js::trim(&text).is_empty() {
            return Err(format!("{FAILED}{name} sent nothing"));
        }
        parse_json(&text).ok_or_else(|| format!("{FAILED}{name} sent no JSON"))
    };
    let snapshot = parse(&state, "`json`")?;
    let tickets = parse(&board, "`board all`");
    // `board all` answers when one tracker did; the others' reasons are on its stderr. A tracker that
    // answered may print there too: shown rather than risk hiding one that failed, as not every failure is
    // a provider's `<name>.sh:` line (`gh api user || exit 1`).
    let not_state = || format!("{FAILED}`json` sent no state of Autopilot's");
    slim_board(&snapshot, &[], vec![]).ok_or_else(not_state)?;
    let tickets = tickets?;
    let Some(tickets) = tickets.as_array() else {
        return Err(format!("{FAILED}`board all` sent no list of tickets"));
    };
    let data = slim_board(&snapshot, tickets, asked).ok_or_else(not_state)?;
    if_it_fits(data, "Your boards are too large to show here")
}

pub fn handle(raw: &Value, engine: Option<Engine>, herdr: impl Fn() -> bool) -> Reply {
    let request = request(raw).ok_or("refused")?;
    if matches!(request, Request::Herdr) {
        return if herdr() {
            Ok(Value::Null)
        } else {
            Err("Couldn't open the Herdr workspace. Run blockodile herdr in a terminal.".into())
        };
    }
    let engine = engine.ok_or("not-installed")?;
    match request {
        Request::Herdr => Ok(Value::Null),
        Request::Board => read_board(engine),
        Request::Act { argv, time, link } => {
            let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
            let said = engine(&argv, time).map_err(|e| no_answer(&e, time))?;
            if said.ok() {
                return Ok(Value::Null);
            }
            let why = if link {
                [lines(&said.text()), lines(&said.error())]
                    .concat()
                    .join("\n")
            } else {
                reason(&said)
            };
            Err(or_exit(why, &said, ""))
        }
        Request::State => {
            let said =
                engine(&["json"], STATE_TIMEOUT).map_err(|e| no_answer(&e, STATE_TIMEOUT))?;
            let today = time::day(time::now_millis());
            let data = parse_json(&said.text())
                .filter(|_| said.ok())
                .and_then(|s| slim_state(&s, &today));
            match data {
                Some(data) => if_it_fits(data, "Autopilot's state is too large to show here"),
                None => Err(or_exit(reason(&said), &said, "Autopilot didn't answer: ")),
            }
        }
    }
}

/// Chrome's one request in, one reply out. `caller` is Chrome's word for which extension asks.
pub fn native_host(caller: &str) -> i32 {
    if caller != crate::places::EXTENSION_ORIGIN {
        err("blockodile: unknown caller\n");
        return 1;
    }
    let file = engine();
    let real = |argv: &[&str], time: u64| {
        ask(
            Command::new(&file).args(argv),
            b"",
            Duration::from_secs(time),
            MOST,
        )
    };
    let herdr = || {
        let mut command = Command::new(launcher());
        ask(
            command.arg("herdr"),
            b"",
            Duration::from_secs(SLOW_TIMEOUT),
            MOST,
        )
        .is_ok_and(|s| s.ok())
    };
    let reply = match read_message(std::io::stdin().lock()) {
        Ok(raw) => handle(&raw, file.exists().then_some(&real as Engine), herdr),
        // Not `refused`: the popup says that one is an older CLI, and this is not.
        Err(why) => Err(format!("Blockodile's helper failed: {}", first_line(&why))),
    };
    if let Some(message) = encode(&framed(reply)) {
        let mut to = std::io::stdout().lock();
        let _ = to.write_all(&message).and_then(|()| to.flush());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_framed() {
        let bytes = encode(&json!({"é": 1})).unwrap_or_default();
        assert_eq!(bytes[..4], [8, 0, 0, 0]);
        assert_eq!(read_message(&bytes[..]), Ok(json!({"é": 1})));
        assert_eq!(
            read_message(&bytes[..6]),
            Err("The message ended early".into())
        );
        assert_eq!(
            read_message(&[1, 0, 1, 0][..]),
            Err("Message of 65537 bytes is over 65536".into())
        );
        assert_eq!(encode(&"x".repeat(MAX_OUT).into()), None);
    }

    #[test]
    fn only_what_the_extension_sends_reaches_the_engine() {
        let argv = |raw: Value| match request(&raw) {
            Some(Request::Act { argv, time, .. }) => Some((argv.join(" "), time)),
            _ => None,
        };
        let act = |more: &str| {
            let text = format!("{{\"type\":\"act\",\"action\":{more}}}");
            argv(parse_json(&text).unwrap_or_default())
        };
        let ran = |argv: &str, time| Some((argv.to_string(), time));
        assert_eq!(act(r#""stop""#), ran("pause", 30));
        assert_eq!(act(r#""start""#), ran("resume", 300));
        assert_eq!(act(r#""refresh""#), ran("refresh", 300));
        assert_eq!(act(r#""approve","id":"A-1""#), ran("approve A-1", 130));
        assert_eq!(act(r#""pause","id":"A-1""#), ran("pause A-1", 30));
        assert_eq!(
            act(r#""order","id":"A-1","to":"up""#),
            ran("order A-1 up 1", 30)
        );
        assert_eq!(
            act(r#""order","id":"A-1","to":"down","places":3"#),
            ran("order A-1 down 3", 30)
        );
        assert_eq!(
            act(r#""queue","url":"https://x.y/$(id)""#),
            ran("run https://x.y/$(id)", 300)
        );
        for bad in [
            r#""approve""#,
            r#""approve","id":"-x""#,
            r#""approve","id":"../x""#,
            r#""approve","id":"A-1","more":1"#,
            r#""stop","id":"A-1""#,
            r#""trust","id":"A-1""#,
            r#""trust-guards""#,
            r#""order","id":"A-1","to":"left""#,
            r#""order","id":"A-1","to":"up","places":0"#,
            r#""order","id":"A-1","to":"up","places":1.5"#,
            r#""queue","url":"http://x.y""#,
            r#""queue","url":"--help""#,
            r#""queue","url":"https://x.y/a b""#,
            r#""queue","url":"https://x.y/a\u0007""#,
        ] {
            assert_eq!(act(bad), None, "{bad}");
        }
        for bad in [
            json!(null),
            json!([]),
            json!({}),
            json!({"type": "state", "x": 1}),
            json!({"type": "act"}),
        ] {
            assert!(request(&bad).is_none(), "{bad}");
        }
    }
}
