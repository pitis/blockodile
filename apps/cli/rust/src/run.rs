//! Running other programs, and the small things every command needs: printing, hashes, random names,
//! options.

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::{ErrorKind, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

/// Prints. A reader that went away is nobody to tell.
pub fn out(text: &str) {
    let mut to = std::io::stdout().lock();
    let _ = to.write_all(text.as_bytes()).and_then(|()| to.flush());
}

pub fn err(text: &str) {
    let _ = std::io::stderr().write_all(text.as_bytes());
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut all, b| {
        let _ = write!(all, "{b:02x}");
        all
    })
}

pub fn sha256(bytes: impl AsRef<[u8]>) -> String {
    hex(&Sha256::digest(bytes))
}

/// A name nobody can guess, for a file made beside another or a branch.
pub fn random_name() -> std::io::Result<String> {
    let mut bytes = [0; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(hex(&bytes))
}

/// Why a program gave no answer.
#[derive(Debug)]
pub enum Broken {
    Start(std::io::Error),
    TimedOut,
    /// It printed more than was asked for.
    TooMuch,
}

impl Broken {
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Start(e) if e.kind() == ErrorKind::NotFound)
    }
}

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Start(e) => write!(f, "{e}"),
            Self::TimedOut => write!(f, "it took too long"),
            Self::TooMuch => write!(f, "it printed too much"),
        }
    }
}

/// What a program said. `code` is none when a signal ended it.
pub struct Said {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Said {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn error(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

const MB: usize = 1024 * 1024;
pub const MOST: usize = 32 * MB;

/// Asks it to end, then ends it: a program that hangs on the way out must not hang this one.
fn stop(child: &mut Child) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: the child was not waited for yet, so its id is still its own.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn reading(from: Option<impl Read + Send + 'static>, most: usize) -> Receiver<Vec<u8>> {
    let (done, all) = channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(from) = from {
            let _ = from.take(most as u64 + 1).read_to_end(&mut bytes);
        }
        let _ = done.send(bytes);
    });
    all
}

/// Runs `command` with `input` on its stdin, for at most `time`, and takes at most `most` bytes of each
/// stream.
pub fn ask(
    command: &mut Command,
    input: &[u8],
    time: Duration,
    most: usize,
) -> Result<Said, Broken> {
    let end = Instant::now() + time;
    let mut child = command
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Broken::Start)?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        // One that reads none of it is not an error.
        thread::spawn(move || drop(stdin.write_all(&input)));
    }
    let streams = [
        reading(child.stdout.take(), most),
        reading(child.stderr.take(), most),
    ];
    let mut said = Vec::new();
    for stream in streams {
        let left = end.saturating_duration_since(Instant::now());
        match stream.recv_timeout(left) {
            Ok(bytes) if bytes.len() > most => {
                stop(&mut child);
                return Err(Broken::TooMuch);
            }
            Ok(bytes) => said.push(bytes),
            Err(_) => {
                stop(&mut child);
                return Err(Broken::TimedOut);
            }
        }
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(1)),
            Ok(None) => {
                stop(&mut child);
                return Err(Broken::TimedOut);
            }
            Err(e) => return Err(Broken::Start(e)),
        }
    };
    let stderr = said.pop().unwrap_or_default();
    Ok(Said {
        code: status.code(),
        stdout: said.pop().unwrap_or_default(),
        stderr,
    })
}

/// Runs `command` in this terminal: its exit code, 1 when it has none.
pub fn hand_over(command: &mut Command) -> i32 {
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            err(&format!(
                "blockodile: {}: {e}\n",
                command.get_program().to_string_lossy()
            ));
            1
        }
    }
}

/// A command's words: `--flag`s that are `known`, one that takes a value (`--from x`, `--from=x`), and the
/// rest.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub flags: Vec<String>,
    pub value: Option<String>,
    pub rest: Vec<String>,
}

impl Args {
    pub fn read(argv: &[String], known: &[&str], valued: Option<&str>) -> Result<Self, String> {
        let mut args = Self::default();
        let mut words = argv.iter();
        while let Some(word) = words.next() {
            if word == "--" {
                args.rest.extend(words.cloned());
                break;
            }
            let (name, value) = word
                .split_once('=')
                .map_or((word.as_str(), None), |(n, v)| (n, Some(v)));
            if !word.starts_with('-') || word == "-" {
                args.rest.push(word.clone());
            } else if known.contains(&name) && value.is_none() {
                args.flags.push(name.into());
            } else if Some(name) == valued {
                let next = value.map(Into::into).or_else(|| words.next().cloned());
                args.value = Some(next.ok_or_else(|| format!("{name} needs a value"))?);
            } else {
                return Err(format!("unknown option \"{word}\""));
            }
        }
        Ok(args)
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, input: &[u8], time: u64, most: usize) -> Result<Said, Broken> {
        ask(
            Command::new("/bin/sh").args(["-c", script]),
            input,
            Duration::from_millis(time),
            most,
        )
    }

    #[test]
    fn a_program_is_asked_and_never_waited_for_too_long() {
        let said = sh("cat; echo no >&2; exit 3", b"yes", 5000, 10).ok();
        let said = said.map(|s| (s.code, s.text(), s.error()));
        assert_eq!(said, Some((Some(3), "yes".into(), "no\n".into())));
        let started = Instant::now();
        // The sleep holds the pipe open after the shell is gone.
        assert!(matches!(
            sh("sleep 20 & wait", b"", 200, 10),
            Err(Broken::TimedOut)
        ));
        assert!(matches!(sh("yes", b"", 5000, 1000), Err(Broken::TooMuch)));
        assert!(started.elapsed() < Duration::from_secs(10));
        // More than a pipe holds, to a program that reads none of it.
        assert!(sh("exit 0", &vec![b'x'; MB], 5000, 10).is_ok_and(|s| s.ok()));
    }

    #[test]
    fn options_are_read() {
        let read = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(ToString::to_string).collect();
            Args::read(&words, &["--json"], Some("--from"))
        };
        let args = read(&["install", "--from", "x", "--json"]).unwrap_or_default();
        assert!(args.has("--json"));
        assert_eq!(args.value.as_deref(), Some("x"));
        assert_eq!(args.rest, ["install"]);
        assert_eq!(
            read(&["--from=y"]).unwrap_or_default().value.as_deref(),
            Some("y")
        );
        assert!(read(&["--jsn"]).is_err() && read(&["--from"]).is_err());
        assert_eq!(read(&["--", "--x"]).unwrap_or_default().rest, ["--x"]);
    }
}
