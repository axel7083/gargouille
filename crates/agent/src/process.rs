//! An agent's process and every process it starts (claude-agent-acp runs Node, which runs
//! shells): stopping the agent ends them all.
//!
//! Unix: the agent leads a process group of its own, which is signalled whole. Windows: the agent
//! is in a job object that kills its processes when it is closed.

use std::collections::VecDeque;
use std::io;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;

use crate::lock;

/// How long the agent has to exit by itself once its input is closed, then to end on `SIGTERM`.
pub(crate) const GRACE: Duration = Duration::from_secs(2);

/// Windows' process creation flag: a console program is started without a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A running agent and its process tree.
#[derive(Debug)]
pub(crate) struct Process {
    child: Child,
    tree: Tree,
}

/// The agent's standard streams.
pub(crate) type Pipes = (ChildStdin, ChildStdout, ChildStderr);

impl Process {
    /// Starts `command`, its standard streams piped.
    pub(crate) fn spawn(mut command: Command) -> io::Result<(Self, Pipes)> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        // The app has no console in a release build: without this, Windows opens a console window
        // for the agent, and closing it ends the agent. The agent's own processes share its
        // (windowless) console.
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn()?;
        let tree = Tree::new(&child);
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("the three streams are piped");
        };
        Ok((Self { child, tree }, (stdin, stdout, stderr)))
    }

    /// How the agent ended, once it did; waits up to `wait` for it.
    pub(crate) async fn exited(&mut self, wait: Duration) -> Option<ExitStatus> {
        tokio::time::timeout(wait, self.child.wait()).await.ok()?.ok()
    }

    /// Once the agent's input is closed: lets it exit for [`GRACE`], then ends the whole tree.
    pub(crate) async fn stop(mut self) -> io::Result<()> {
        let exited = tokio::time::timeout(GRACE, self.child.wait()).await.is_ok();
        #[cfg(unix)]
        self.tree.terminate().await?;
        #[cfg(not(unix))]
        self.tree.kill();
        if !exited {
            // Already ended with its tree, unless the tree could not be followed.
            let _ = self.child.start_kill();
            self.child.wait().await?;
        }
        Ok(())
    }
}

impl Drop for Process {
    /// Not stopped: kills the tree now. Best effort, nothing to report it to.
    fn drop(&mut self) {
        self.tree.kill();
    }
}

/// How much of the agent's standard error is kept: the last lines, within a size.
const TAIL_LINES: usize = 40;
const TAIL_BYTES: usize = 8 * 1024;

/// The end of the agent's standard error, told when it crashes. Every line is also logged.
#[derive(Debug, Clone)]
pub(crate) struct StderrTail {
    lines: Arc<Mutex<VecDeque<String>>>,
    /// Whether the stream ended.
    ended: watch::Receiver<bool>,
}

impl StderrTail {
    /// Reads `stderr` until it ends, logging each line as `program`'s.
    pub(crate) fn read(stderr: ChildStderr, program: String) -> Self {
        let lines = Arc::new(Mutex::new(VecDeque::new()));
        let (end, ended) = watch::channel(false);
        let tail = Arc::clone(&lines);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                tracing::debug!(agent = program, "{line}");
                keep(&mut lock(&tail), line);
            }
            let _ = end.send(true);
        });
        Self { lines, ended }
    }

    /// The last lines, once the stream ended or after `wait`.
    pub(crate) async fn last_lines(&self, wait: Duration) -> String {
        let mut ended = self.ended.clone();
        let _ = tokio::time::timeout(wait, ended.wait_for(|ended| *ended)).await;
        lock(&self.lines)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Appends `line`, dropping the oldest beyond [`TAIL_LINES`] or [`TAIL_BYTES`].
fn keep(lines: &mut VecDeque<String>, mut line: String) {
    if line.len() > TAIL_BYTES {
        let mut start = line.len() - TAIL_BYTES;
        while !line.is_char_boundary(start) {
            start += 1;
        }
        line.drain(..start);
    }
    lines.push_back(line);
    let mut bytes: usize = lines.iter().map(String::len).sum();
    while lines.len() > TAIL_LINES || bytes > TAIL_BYTES {
        bytes -= lines.pop_front().map_or(0, |line| line.len());
    }
}

#[cfg(unix)]
#[derive(Debug)]
struct Tree {
    /// The agent's process group; `None` once it was ended.
    group: Option<rustix::process::Pid>,
}

#[cfg(unix)]
impl Tree {
    fn new(child: &Child) -> Self {
        let group = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(rustix::process::Pid::from_raw);
        Self { group }
    }

    /// `SIGTERM` to the group, then `SIGKILL` to what is left after [`GRACE`].
    async fn terminate(&mut self) -> io::Result<()> {
        use rustix::process::{Signal, kill_process_group, test_kill_process_group};

        let Some(group) = self.group else { return Ok(()) };
        if signal(kill_process_group(group, Signal::TERM))? {
            let deadline = tokio::time::Instant::now() + GRACE;
            while test_kill_process_group(group).is_ok() && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            signal(kill_process_group(group, Signal::KILL))?;
        }
        self.group = None;
        Ok(())
    }

    fn kill(&mut self) {
        if let Some(group) = self.group.take() {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    }
}

/// Whether a signal reached the group: `false` when nothing is left in it. macOS answers `EPERM`
/// for a group of zombies only; the group is our own child's, so that means nothing to stop.
#[cfg(unix)]
fn signal(result: rustix::io::Result<()>) -> io::Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(rustix::io::Errno::SRCH | rustix::io::Errno::PERM) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(windows)]
#[derive(Debug)]
struct Tree {
    /// The agent's job: closing it kills every process in it. `None` once closed.
    job: Option<win32job::Job>,
}

#[cfg(windows)]
impl Tree {
    /// The processes the agent starts join its job. One it starts before it joins escapes it.
    fn new(child: &Child) -> Self {
        let job = || -> Result<win32job::Job, win32job::JobError> {
            let mut limits = win32job::ExtendedLimitInfo::new();
            limits.limit_kill_on_job_close();
            let job = win32job::Job::create_with_limit_info(&limits)?;
            if let Some(handle) = child.raw_handle() {
                job.assign_process(handle as isize)?;
            }
            Ok(job)
        };
        let job = job()
            .inspect_err(|error| tracing::warn!("the agent's processes will outlive it: {error}"))
            .ok();
        Self { job }
    }

    fn kill(&mut self) {
        self.job = None;
    }
}

#[cfg(not(any(unix, windows)))]
#[derive(Debug)]
struct Tree;

#[cfg(not(any(unix, windows)))]
impl Tree {
    fn new(_child: &Child) -> Self {
        Self
    }

    fn kill(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_keeps_the_last_lines_within_its_size() {
        let mut lines = VecDeque::new();
        for number in 0..100 {
            keep(&mut lines, format!("line {number}"));
        }
        assert_eq!(lines.len(), TAIL_LINES);
        assert_eq!(lines.front().map(String::as_str), Some("line 60"));

        keep(&mut lines, "é".repeat(TAIL_BYTES));
        assert_eq!(lines.len(), 1, "one line fills it");
        assert!(lines[0].len() <= TAIL_BYTES && lines[0].chars().all(|c| c == 'é'));
    }
}
