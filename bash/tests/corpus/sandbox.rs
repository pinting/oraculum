//! Running what was generated, where it can do no harm.
//!
//! Every script gets a directory of its own, a fixed environment and a `PATH`
//! that leads to a handful of tools. Landlock keeps it to that: the system may
//! be read, only the directory may be written, no TCP connection may be opened
//! and no process outside may be signalled. A kernel that cannot promise the
//! first two fails the test rather than running anything without them.
//!
//! The restriction applies to a thread and whatever it starts, and cannot be
//! taken back, so each script is started from a thread made for the purpose.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use landlock::{
    path_beneath_rules, Access, AccessFs, AccessNet, CompatLevel, Compatible, Ruleset, RulesetAttr,
    RulesetCreatedAttr, RulesetError, Scope, ABI,
};

/// The binaries a script may be written with. All of them are in any base
/// system.
const TOOLS: &[&str] = &[
    "basename", "cat", "cp", "cut", "date", "dirname", "echo", "env", "false", "find", "grep",
    "head", "ls", "mkdir", "mktemp", "mv", "paste", "printf", "pwd", "rm", "sed", "seq", "sleep",
    "sort", "stat", "tail", "tee", "test", "touch", "tr", "true", "uniq", "wc", "xargs",
];

/// The files a script finds next to it.
const FILES: &[(&str, &str)] = &[
    ("notes.txt", "first line\nsecond line\n\nfourth line\n"),
    ("numbers.txt", "3\n1\n2\n"),
    ("users.csv", "ada,36\ngrace,85\nlinus,54\n"),
    ("logs/app.log", "INFO start\nERROR disk\nINFO stop\n"),
    ("logs/web.log", "INFO start\nWARN slow\n"),
];

/// The one of them that can be run.
const PROGRAM: &str = "logs/report.sh";

/// The outer variables no script may assign. Bash itself assigns some of the
/// others.
const GUARDED: &str = "readonly HOME PATH LANG PROJECT RETRIES";

const TIMEOUT: Duration = Duration::from_secs(10);
const OUTPUT_LIMIT: u64 = 1 << 20;

pub struct Sandbox {
    root: PathBuf,
    bin: PathBuf,
    timeout: Duration,
}

/// What a script is given, which is the choice of whoever runs it.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub arguments: &'a [&'a str],
    pub text: &'a str,
    /// Whether a variable that has no value ends the script. Without that it is
    /// nothing at all, which is another way to go wrong.
    pub is_strict: bool,
}

impl Input<'_> {
    pub const NONE: Input<'static> = Input {
        arguments: &[],
        text: "",
        is_strict: true,
    };
}

/// What nobody has thought of who reads a number and does not look at it.
pub const HOSTILE: &[Input<'_>] = &[
    Input {
        arguments: &["08", "-5"],
        text: "08\n\n-3\na b\n",
        is_strict: true,
    },
    Input {
        arguments: &["", "0"],
        text: "\n0\n99999999999999999999\n*\n",
        is_strict: false,
    },
    Input {
        arguments: &["a b", "x[y]"],
        text: "PATH\n-\n5 6\n1+\n",
        is_strict: true,
    },
    Input {
        arguments: &["99999999999999999999", "1.5"],
        text: "-0\n]\n0x\n$(ls)\n",
        is_strict: false,
    },
    Input {
        arguments: &["-1", "3"],
        text: "",
        is_strict: true,
    },
];

pub struct Outcome {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl Sandbox {
    pub fn new() -> io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);

        let name = format!(
            "bash-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );

        let root = std::env::temp_dir().canonicalize()?.join(name);
        let bin = root.join("bin");

        fs::create_dir_all(&bin)?;

        for tool in TOOLS {
            symlink(find(tool)?, bin.join(tool))?;
        }

        let sandbox = Self {
            root,
            bin,
            timeout: TIMEOUT,
        };
        sandbox.prepare()?;

        Ok(sandbox)
    }

    /// The same, for scripts that may well never end.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;

        self
    }

    /// The environment every script starts with. It is made up: nothing of the
    /// one the tests run in reaches a script.
    pub fn environment(&self) -> BTreeMap<OsString, OsString> {
        let pairs: [(&str, OsString); 5] = [
            ("HOME", self.work().into()),
            ("LANG", "C.UTF-8".into()),
            ("PATH", self.bin.clone().into()),
            ("PROJECT", "oraculum".into()),
            ("RETRIES", "3".into()),
        ];

        pairs
            .into_iter()
            .map(|(name, value)| (name.into(), value))
            .collect()
    }

    /// The directory every script starts in.
    pub fn work(&self) -> PathBuf {
        self.root.join("work")
    }

    /// Run `script`, and fail if Bash had anything to say about it.
    pub fn check(&self, script: &str, input: Input<'_>) -> Result<Outcome, String> {
        let outcome = self
            .run(script, input)
            .map_err(|error| format!("could not be run: {error}"))?;

        match complaint(&outcome) {
            Some(complaint) => Err(complaint),
            None => Ok(outcome),
        }
    }

    /// Run `script` in a clean directory.
    pub fn run(&self, script: &str, input: Input<'_>) -> io::Result<Outcome> {
        self.prepare()?;

        // A variable that has no value ends the script, and so does an
        // assignment to one that is not its own.
        let path = self.root.join("script");
        let strict = if input.is_strict { "set -u; " } else { "" };
        fs::write(&path, format!("{strict}{GUARDED}\n{script}\n"))?;

        let typed = self.root.join("stdin");
        fs::write(&typed, input.text)?;

        // Files rather than pipes: a script that leaves something running in
        // the background would keep a pipe open.
        let stdout = tempfile(&self.root.join("stdout"))?;
        let stderr = tempfile(&self.root.join("stderr"))?;

        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    self.confine().map_err(io::Error::other)?;
                    self.start(&path, input.arguments, File::open(&typed)?, stdout, stderr)
                })
                .join()
                .expect("the sandbox panicked")
        })
    }

    fn prepare(&self) -> io::Result<()> {
        let work = self.work();

        if work.exists() {
            remove(&work)?;
        }

        for (name, text) in FILES {
            let path = work.join(name);

            fs::create_dir_all(path.parent().expect("a file is in a directory"))?;
            fs::write(path, text)?;
        }

        let program = work.join(PROGRAM);
        fs::write(&program, "#!/bin/sh\necho \"ran with $#\"\n")?;
        fs::set_permissions(program, fs::Permissions::from_mode(0o755))
    }

    /// Give up everything this thread does not need, for good.
    fn confine(&self) -> Result<(), RulesetError> {
        let abi = ABI::V3;
        let reads = AccessFs::from_read(abi);

        Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(abi))?
            // Newer kernels can do more. An older one still confines files.
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessNet::from_all(ABI::V4))?
            .scope(Scope::from_all(ABI::V6))?
            .create()?
            .add_rules(path_beneath_rules(
                ["/usr", "/bin", "/lib", "/lib64", "/etc", "/dev/urandom"],
                reads,
            ))?
            .add_rules(path_beneath_rules([&self.root], reads))?
            .add_rules(path_beneath_rules(["/dev/null"], AccessFs::from_all(abi)))?
            .add_rules(path_beneath_rules([self.work()], AccessFs::from_all(abi)))?
            .restrict_self()?;

        Ok(())
    }

    fn start(
        &self,
        script: &Path,
        arguments: &[&str],
        stdin: File,
        mut stdout: File,
        mut stderr: File,
    ) -> io::Result<Outcome> {
        let mut command = Command::new("/bin/bash");

        command
            .args(["--noprofile", "--norc"])
            .arg(script)
            .args(arguments)
            .env_clear()
            .envs(self.environment())
            .current_dir(self.work())
            .stdin(stdin)
            .stdout(stdout.try_clone()?)
            .stderr(stderr.try_clone()?)
            .process_group(0);

        // SAFETY: `limit` makes nothing but system calls.
        unsafe {
            command.pre_exec(limit);
        }

        let mut child = command.spawn()?;
        let group = -(child.id() as i32);
        let started = Instant::now();

        let status = loop {
            if let Some(status) = child.try_wait()? {
                break Ok(status);
            }

            if started.elapsed() > self.timeout {
                break Err(io::Error::new(io::ErrorKind::TimedOut, "it took too long"));
            }

            std::thread::sleep(Duration::from_micros(500));
        };

        // SAFETY: the group is the one just started, whoever is left of it.
        unsafe {
            libc::kill(group, libc::SIGKILL);
        }

        if status.is_err() {
            child.wait()?;
        }

        Ok(Outcome {
            status: status?,
            stdout: contents(&mut stdout)?,
            stderr: contents(&mut stderr)?,
        })
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = remove(&self.root);
    }
}

/// Remove a directory. What was killed a moment ago may still be putting files
/// into it.
fn remove(directory: &Path) -> io::Result<()> {
    for _ in 0..100 {
        if fs::remove_dir_all(directory).is_ok() {
            return Ok(());
        }

        std::thread::sleep(Duration::from_millis(10));
    }

    fs::remove_dir_all(directory)
}

fn find(tool: &str) -> io::Result<PathBuf> {
    ["/usr/bin", "/bin"]
        .iter()
        .map(|directory| Path::new(directory).join(tool))
        .find(|path| path.exists())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("there is no {tool}")))
}

fn tempfile(path: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

fn contents(file: &mut File) -> io::Result<String> {
    let mut bytes = Vec::new();

    file.rewind()?;
    file.take(OUTPUT_LIMIT).read_to_end(&mut bytes)?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// What a runaway script runs into before the timeout.
fn limit() -> io::Result<()> {
    let limits = [
        (libc::RLIMIT_CPU, 5),
        (libc::RLIMIT_FSIZE, OUTPUT_LIMIT),
        (libc::RLIMIT_CORE, 0),
        (libc::RLIMIT_AS, 1 << 30),
    ];

    for (resource, most) in limits {
        let limit = libc::rlimit {
            rlim_cur: most,
            rlim_max: most,
        };

        // SAFETY: `limit` is a valid structure for the length of the call.
        if unsafe { libc::setrlimit(resource, &limit) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }

    Ok(())
}

/// What Bash found wrong with a script, if anything.
///
/// Some things are no fault of the grammar's: a file that is not there, and an
/// element that is not in an array. The array itself is, or it would not have
/// been offered, but nothing says how much is in it.
fn complaint(outcome: &Outcome) -> Option<String> {
    let excused = |message: &str| {
        [
            "No such file or directory",
            "Is a directory",
            "Not a directory",
            "Permission denied",
            "File name too long",
            "]: unbound variable",
        ]
        .iter()
        .any(|reason| message.lines().any(|line| line.ends_with(reason)))
    };

    if let Some(signal) = outcome.status.signal() {
        return Some(format!("signal {signal}"));
    }

    // A message quoting a name that has a line break in it runs over several
    // lines, so one lasts until the next begins.
    let mut messages: Vec<&str> = outcome.stderr.split("/script: line ").skip(1).collect();

    // What the script left running is killed once it is over, perhaps in the
    // middle of a message.
    if !outcome.stderr.ends_with('\n') {
        messages.pop();
    }

    messages
        .into_iter()
        .map(|message| match message.rfind('\n') {
            Some(end) => &message[..end],
            None => message,
        })
        .find(|message| !excused(message))
        .map(str::to_string)
}
