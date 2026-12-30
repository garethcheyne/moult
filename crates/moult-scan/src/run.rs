//! Runs another program and waits for it, but not for ever.

use std::{
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{channel, Receiver},
    time::{Duration, Instant},
};

use crate::issues;

pub struct Done {
    /// `None` if something else ended it.
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}
impl Done {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

#[derive(Debug)]
pub enum Stop {
    /// It didn't start.
    Start(io::Error),
    /// It took too long, so it was stopped.
    Late,
}

/// What to stop when a program takes too long.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Halt {
    /// It and everything it started. Many tools are small scripts that start the real program.
    All,
    /// Only itself, for a program that asks a service to do the work or starts one that must stay.
    One,
}

pub fn run(c: &mut Command, input: Option<&str>, limit: Duration, halt: Halt) -> Result<Done, Stop> {
    let done = work(c, input, limit, halt);
    match &done {
        // A tool that isn't installed is no problem.
        Err(Stop::Start(e)) if e.kind() != io::ErrorKind::NotFound => {
            issues::note(|| format!("{} didn’t start: {e}", title(c)));
        }
        Err(Stop::Late) => issues::note(|| format!("{} was stopped after {} seconds", title(c), limit.as_secs())),
        Ok(d) if failed(c, d) => issues::note(|| {
            let code = d.code.map_or("no code".into(), |n| format!("code {n}"));
            format!("{} failed with {code}{}", title(c), words(c, d))
        }),
        _ => {}
    }
    done
}

fn is_git(c: &Command) -> bool {
    Path::new(c.get_program())
        .file_stem()
        .is_some_and(|n| n.eq_ignore_ascii_case("git"))
}

/// Git answers no with 1, which is no problem.
fn failed(c: &Command, d: &Done) -> bool {
    !d.ok() && !(is_git(c) && d.code == Some(1))
}

/// The command, for the problem log. Git's can name a remote with a password in it, so only its
/// plain words and the folder it looked at are given.
fn title(c: &Command) -> String {
    let mut out = c.get_program().to_string_lossy().into_owned();
    let mut folder = false;
    for a in c.get_args() {
        let a = a.to_string_lossy();
        let plain = a.chars().all(|c| c.is_ascii_lowercase() || c == '-') || a == "-C";
        if !is_git(c) || plain || folder {
            out.push(' ');
            out.push_str(&a);
        }
        folder = a == "-C";
    }
    out
}

/// What it said about failing.
fn words(c: &Command, d: &Done) -> String {
    if is_git(c) {
        return ". Its own words are left out, as they can hold a password".into();
    }
    let said = if d.err.trim().is_empty() { &d.out } else { &d.err };
    let said: String = said.trim().chars().take(800).collect();
    format!("\n{said}")
}

fn work(c: &mut Command, input: Option<&str>, limit: Duration, halt: Halt) -> Result<Done, Stop> {
    if input.is_some() {
        c.stdin(Stdio::piped());
    }
    let end = Instant::now() + limit;
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Stop::Start)?;
    let family = (halt == Halt::All).then(|| Family::of(&child));
    let out = read(child.stdout.take());
    let err = read(child.stderr.take());
    if let (Some(text), Some(mut pipe)) = (input.map(str::to_owned), child.stdin.take()) {
        // On its own thread: a program that never reads would block this one.
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let mut pause = Duration::from_millis(2);
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                // Something it left running can hold on to its output.
                let text = |r: Receiver<String>| r.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
                return Ok(Done {
                    code: s.code(),
                    out: text(out),
                    err: text(err),
                });
            }
            Ok(None) if Instant::now() < end => std::thread::sleep(pause),
            _ => {
                if let Some(f) = &family {
                    f.stop();
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(Stop::Late);
            }
        }
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

fn read(pipe: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (send, get) = channel();
    std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut b);
        }
        let _ = send.send(String::from_utf8_lossy(&b).into_owned());
    });
    get
}

/// A program and everything it starts, as a Windows job. Closing the job stops nothing.
#[cfg(windows)]
struct Family(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl Family {
    fn of(child: &Child) -> Family {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: both arguments may be null, and the child's handle is open while `child` lives.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !job.is_null() {
                AssignProcessToJobObject(job, child.as_raw_handle() as _);
            }
            Family(job)
        }
    }
    fn stop(&self) {
        if !self.0.is_null() {
            // SAFETY: the job is open until this is dropped, and holds only what Moult started.
            unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
        }
    }
}
#[cfg(windows)]
impl Drop for Family {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: opened above and closed once.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}
#[cfg(not(windows))]
struct Family;
#[cfg(not(windows))]
impl Family {
    fn of(_: &Child) -> Family {
        Family
    }
    fn stop(&self) {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::quiet;

    #[test]
    fn output_and_failure_come_back() {
        let d = run(
            quiet("cmd").args(["/c", "echo hi& echo no>&2& exit 3"]),
            None,
            Duration::from_secs(20),
            Halt::All,
        )
        .unwrap();
        assert_eq!(
            (d.code, d.ok(), d.out.trim(), d.err.trim()),
            (Some(3), false, "hi", "no")
        );
        let d = run(
            &mut quiet("sort"),
            Some("b\r\na\r\n"),
            Duration::from_secs(20),
            Halt::All,
        )
        .unwrap();
        assert_eq!(d.out.split_whitespace().collect::<Vec<_>>(), ["a", "b"]);
        assert!(matches!(
            run(
                &mut quiet("moult-no-such-tool"),
                None,
                Duration::from_secs(1),
                Halt::All
            ),
            Err(Stop::Start(_))
        ));
    }

    #[test]
    fn the_log_never_gets_what_git_said_or_was_told() {
        let mut c = quiet("git");
        c.args([
            "-c",
            "core.x=1",
            "-C",
            r"C:\My code",
            "push",
            "--quiet",
            "https://me:pw@host/x",
        ]);
        assert_eq!(title(&c), r"git -c -C C:\My code push --quiet");
        let mut d = Done {
            code: Some(1),
            out: String::new(),
            err: "pw".into(),
        };
        assert!(!failed(&c, &d));
        d.code = Some(128);
        assert!(failed(&c, &d) && !words(&c, &d).contains("pw"));
        let mut c = quiet("docker");
        c.args(["image", "rm", "a:1"]);
        assert_eq!(
            (title(&c).as_str(), words(&c, &d).as_str()),
            ("docker image rm a:1", "\npw")
        );
    }

    #[test]
    fn what_a_slow_tool_started_is_stopped_with_it() {
        let t = tempfile::tempdir().unwrap();
        // Like npm: a script that starts the program doing the work.
        let ping = t.path().join("moult-slow.exe");
        let system = std::env::var_os("SystemRoot").unwrap();
        std::fs::copy(std::path::Path::new(&system).join(r"System32\ping.exe"), &ping).unwrap();
        let script = t.path().join("tool.cmd");
        std::fs::write(&script, format!("@\"{}\" -n 60 127.0.0.1\r\n", ping.display())).unwrap();
        let start = Instant::now();
        let r = run(&mut quiet(&script), None, Duration::from_secs(2), Halt::All);
        assert!(matches!(r, Err(Stop::Late)));
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
        std::thread::sleep(Duration::from_millis(500));
        // Windows doesn't delete a program that is running.
        std::fs::remove_file(&ping).unwrap();
    }
}
