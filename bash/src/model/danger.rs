//! Which commands are known to leave everything as it was.
//!
//! No list of the commands that delete or change something could ever be whole,
//! so this is one of those that do not. Anything that is not on it counts as
//! dangerous: a tool nobody has heard of, a program of the directory, and a
//! known one that is used in a way that writes.
//!
//! None of this keeps a command from being written. It only decides how much a
//! person is asked before one is run, so in doubt it errs on the side of
//! asking.

/// A word of a command, as far as it can be told by reading the script.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Argument {
    /// What the word says, without its quotes, and with [`UNKNOWN`] for a value
    /// that only running the script would tell.
    pub text: String,
    /// Whether an expansion may make another word of it, or several: one that
    /// could turn out to be an option.
    pub is_open: bool,
}

/// Stands for text that is not known. A word of Bash cannot have it otherwise.
pub const UNKNOWN: char = '\0';

impl Argument {
    /// The text, if it is clear what kind of word it is: an option whose name
    /// is not known all the way could be any.
    fn known(&self) -> Option<&str> {
        let is_known =
            !self.is_open && !(self.text.starts_with('-') && self.text.contains(UNKNOWN));

        is_known.then_some(self.text.as_str())
    }
}

/// Commands that read, whatever their arguments.
const READERS: &[&str] = &[
    ":",
    "[",
    "arch",
    "b2sum",
    "base32",
    "base64",
    "basename",
    "bc",
    "cal",
    "cat",
    "cksum",
    "cmp",
    "column",
    "comm",
    "cut",
    "df",
    "diff",
    "dir",
    "dirname",
    "du",
    "echo",
    "egrep",
    "expand",
    "expr",
    "factor",
    "false",
    "fgrep",
    "fmt",
    "fold",
    "free",
    "getconf",
    "getent",
    "grep",
    "groups",
    "head",
    "hexdump",
    "hostid",
    "id",
    "iostat",
    "join",
    "jq",
    "last",
    "ls",
    "lsattr",
    "lsblk",
    "lscpu",
    "lsmod",
    "lsof",
    "lspci",
    "lsusb",
    "md5sum",
    "nl",
    "nm",
    "nproc",
    "numfmt",
    "objdump",
    "od",
    "paste",
    "pathchk",
    "pgrep",
    "pidof",
    "printenv",
    "ps",
    "pstree",
    "readelf",
    "readlink",
    "realpath",
    "rev",
    "seq",
    "sha1sum",
    "sha224sum",
    "sha256sum",
    "sha384sum",
    "sha512sum",
    "size",
    "sleep",
    "stat",
    "strings",
    "sum",
    "tac",
    "tail",
    "test",
    "tr",
    "true",
    "tty",
    "type",
    "uname",
    "unexpand",
    "uptime",
    "vdir",
    "vmstat",
    "w",
    "wc",
    "whereis",
    "which",
    "who",
    "whoami",
    "yes",
    "zcat",
    "zgrep",
];

/// A command that reads unless it is told to do something else.
struct Careful {
    name: &'static str,
    /// The options that have it write, or run something.
    writes: &'static [&'static str],
    /// The options followed by a word of their own, where operands count.
    valued: &'static [&'static str],
    /// How many operands it takes before one of them is written to.
    operands: usize,
}

const CAREFUL: &[Careful] = &[
    Careful {
        name: "date",
        writes: &["-s", "--set"],
        valued: &["-d", "-f", "-r", "--date", "--file", "--reference"],
        operands: 0,
    },
    Careful {
        name: "fd",
        writes: &["-x", "-X", "--exec", "--exec-batch"],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "file",
        writes: &["-C", "--compile"],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "hostname",
        writes: &["-b", "-F", "--boot", "--file"],
        valued: &[],
        operands: 0,
    },
    Careful {
        name: "journalctl",
        writes: &[
            "--cursor-file",
            "--flush",
            "--relinquish-var",
            "--rotate",
            "--setup-keys",
            "--sync",
            "--update-catalog",
            "--vacuum-files",
            "--vacuum-size",
            "--vacuum-time",
        ],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "rg",
        writes: &["--hostname-bin", "--pre"],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "sort",
        writes: &["-o", "--compress-program", "--output"],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "ss",
        writes: &["-D", "-K", "--diag", "--kill"],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "tree",
        writes: &["-o", "-R"],
        valued: &[],
        operands: usize::MAX,
    },
    Careful {
        name: "uniq",
        writes: &[],
        valued: &["-f", "-s", "-w"],
        operands: 1,
    },
];

/// A command that runs the one named by its arguments.
struct Launcher {
    name: &'static str,
    flags: &'static [&'static str],
    valued: &'static [&'static str],
    /// How many words of its own come before the command.
    operands: usize,
    /// Whether it adds arguments to the command that nobody has read.
    appends: bool,
}

const LAUNCHERS: &[Launcher] = &[
    Launcher {
        name: "ionice",
        flags: &["-t"],
        valued: &["-c", "-n"],
        operands: 0,
        appends: false,
    },
    Launcher {
        name: "nice",
        flags: &[],
        valued: &["-n"],
        operands: 0,
        appends: false,
    },
    Launcher {
        name: "stdbuf",
        flags: &[],
        valued: &["-e", "-i", "-o"],
        operands: 0,
        appends: false,
    },
    Launcher {
        name: "timeout",
        flags: &["-v", "--foreground", "--preserve-status", "--verbose"],
        valued: &["-k", "-s"],
        operands: 1,
        appends: false,
    },
    Launcher {
        name: "xargs",
        flags: &["-0", "-r", "-t", "--no-run-if-empty", "--null", "--verbose"],
        valued: &["-I", "-L", "-P", "-a", "-d", "-n", "-s"],
        operands: 0,
        appends: true,
    },
];

/// The subcommands that read, of the tools that are made of subcommands, and
/// the options that have any of them write after all, or run something.
const SUBCOMMANDS: &[(&str, &[&str], &[&str])] = &[
    (
        "apt",
        &["depends", "list", "policy", "rdepends", "search", "show"],
        &["-c", "-o", "--config-file", "--option"],
    ),
    (
        "docker",
        &[
            "diff", "history", "images", "info", "inspect", "logs", "port", "ps", "search",
            "stats", "top", "version",
        ],
        &[],
    ),
    (
        "kubectl",
        &[
            "api-resources",
            "api-versions",
            "describe",
            "events",
            "explain",
            "get",
            "logs",
            "top",
            "version",
        ],
        &["--cache-dir", "--profile", "--profile-output"],
    ),
    (
        "pip",
        &["check", "freeze", "list", "show"],
        &["--cache-dir", "--log"],
    ),
    (
        "podman",
        &[
            "diff", "history", "images", "info", "inspect", "logs", "port", "ps", "search",
            "stats", "top", "version",
        ],
        &[],
    ),
    (
        "systemctl",
        &[
            "cat",
            "is-active",
            "is-enabled",
            "is-failed",
            "is-system-running",
            "list-dependencies",
            "list-sockets",
            "list-timers",
            "list-unit-files",
            "list-units",
            "show",
            "status",
        ],
        &[],
    ),
];

const GIT_READS: &[&str] = &[
    "blame",
    "cat-file",
    "check-ignore",
    "cherry",
    "count-objects",
    "describe",
    "diff",
    "diff-files",
    "diff-index",
    "diff-tree",
    "for-each-ref",
    "grep",
    "log",
    "ls-files",
    "ls-remote",
    "ls-tree",
    "merge-base",
    "name-rev",
    "range-diff",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "show-branch",
    "show-ref",
    "status",
    "var",
    "version",
    "whatchanged",
];

/// What has a subcommand of git that reads write after all, or run something.
const GIT_WRITES: &[&str] = &[
    "-O",
    "--exec",
    "--ext-diff",
    "--open-files-in-pager",
    "--output",
    "--upload-pack",
];

/// A subcommand of git that both lists and changes.
struct Listing {
    name: &'static str,
    /// Whether it lists when it is told nothing else.
    bare: bool,
    /// The options that change nothing about that, with no operands around.
    alone: &'static [&'static str],
    /// The first words that have it list, whatever operands follow.
    first: &'static [&'static str],
}

const GIT_LISTINGS: &[Listing] = &[
    Listing {
        name: "branch",
        bare: true,
        alone: &[
            "-a",
            "-r",
            "-v",
            "-vv",
            "--all",
            "--list",
            "--remotes",
            "--show-current",
            "--verbose",
        ],
        first: &["-l", "--contains", "--list", "--merged", "--no-merged"],
    },
    Listing {
        name: "config",
        bare: false,
        alone: &["-l", "--global", "--list", "--local", "--system"],
        first: &["get", "list", "--get", "--get-all", "--get-regexp"],
    },
    Listing {
        name: "reflog",
        bare: true,
        alone: &[],
        first: &["show"],
    },
    Listing {
        name: "remote",
        bare: true,
        alone: &["-v", "--verbose"],
        first: &["get-url", "show"],
    },
    Listing {
        name: "stash",
        bare: false,
        alone: &[],
        first: &["list", "show"],
    },
    Listing {
        name: "submodule",
        bare: true,
        alone: &[],
        first: &["status", "summary"],
    },
    Listing {
        name: "tag",
        bare: true,
        alone: &["-l", "-n", "--list"],
        first: &["-l", "--list"],
    },
    Listing {
        name: "worktree",
        bare: false,
        alone: &[],
        first: &["list"],
    },
];

/// Whether running `name` with `arguments` could delete or change something.
pub fn is_dangerous(name: &str, arguments: &[Argument]) -> bool {
    !only_reads(name, arguments)
}

fn only_reads(name: &str, arguments: &[Argument]) -> bool {
    if READERS.contains(&name) {
        return true;
    }

    if let Some(launcher) = LAUNCHERS.iter().find(|launcher| launcher.name == name) {
        return launcher.only_reads(arguments);
    }

    // From here on it depends on what the words are, so all have to be known.
    let words: Option<Vec<&str>> = arguments.iter().map(Argument::known).collect();

    let Some(words) = words else {
        return false;
    };

    if let Some(careful) = CAREFUL.iter().find(|careful| careful.name == name) {
        return careful.only_reads(&words);
    }

    if let Some((_, reads, writes)) = SUBCOMMANDS.iter().find(|(tool, ..)| *tool == name) {
        return words.first().is_some_and(|first| reads.contains(first))
            && !gives_any(&words, writes);
    }

    match name {
        "awk" | "gawk" | "mawk" => awk_only_reads(&words),
        "env" => env_only_reads(&words),
        "find" => find_only_reads(&words),
        "git" => git_only_reads(&words),
        "sed" => sed_only_reads(&words),
        _ => false,
    }
}

/// Whether `word` gives `option`, in any of the ways there are to: a letter
/// among others, or a long name that is cut short.
fn gives(word: &str, option: &str) -> bool {
    if option.starts_with("--") {
        let name = word.split('=').next().unwrap_or_default();

        return name.len() > 2 && name.starts_with("--") && option.starts_with(name);
    }

    word.starts_with('-') && !word.starts_with("--") && word.contains(&option[1..])
}

fn gives_any(words: &[&str], options: &[&str]) -> bool {
    words
        .iter()
        .any(|word| options.iter().any(|option| gives(word, option)))
}

impl Careful {
    /// Whether `word` only says how to print: `date +%F`
    fn formats(&self, word: &str) -> bool {
        self.name == "date" && word.starts_with('+')
    }

    fn only_reads(&self, words: &[&str]) -> bool {
        if gives_any(words, self.writes) {
            return false;
        }

        let mut operands = 0;
        let mut words = words.iter();

        while let Some(&word) = words.next() {
            if word == "--" {
                operands += words.by_ref().count();
            } else if self.valued.contains(&word) {
                words.next();
            } else if word == "-" || !(word.starts_with('-') || self.formats(word)) {
                operands += 1;
            }
        }

        operands <= self.operands
    }
}

impl Launcher {
    fn only_reads(&self, arguments: &[Argument]) -> bool {
        let mut rest = arguments;
        let mut operands = self.operands;

        while let Some((argument, after)) = rest.split_first() {
            let Some(word) = argument.known() else {
                return false;
            };

            if self.valued.contains(&word) {
                rest = after.get(1..).unwrap_or_default();
            } else if self.flags.contains(&word)
                || self.valued.iter().any(|option| word.starts_with(option))
            {
                rest = after;
            } else if operands > 0 && !word.starts_with('-') {
                operands -= 1;
                rest = after;
            } else {
                let mut arguments = after.to_vec();

                if self.appends {
                    arguments.push(Argument {
                        text: String::new(),
                        is_open: true,
                    });
                }

                return only_reads(word, &arguments);
            }
        }

        // With nothing to run there is nothing to fear.
        true
    }
}

fn find_only_reads(words: &[&str]) -> bool {
    let mut words = words.iter();

    while let Some(&word) = words.next() {
        match word {
            "-delete" | "-fls" | "-fprint" | "-fprint0" | "-fprintf" => return false,
            "-exec" | "-execdir" | "-ok" | "-okdir" => {
                let command: Vec<Argument> = words
                    .by_ref()
                    .take_while(|word| !matches!(**word, ";" | "+"))
                    .map(|word| Argument {
                        text: word.to_string(),
                        // The name of a file always starts with a directory.
                        is_open: false,
                    })
                    .collect();

                let harmless = command
                    .split_first()
                    .is_some_and(|(name, arguments)| only_reads(&name.text, arguments));

                if !harmless {
                    return false;
                }
            }
            _ => {}
        }
    }

    true
}

/// Only what cannot change which program is run may be set.
fn env_only_reads(words: &[&str]) -> bool {
    let is_setting = |word: &&&str| {
        word.split_once('=').is_some_and(|(name, _)| {
            name.starts_with("LC_") || matches!(name, "LANG" | "LANGUAGE" | "TZ")
        })
    };

    let settings = words.iter().take_while(is_setting).count();

    let Some((name, arguments)) = words[settings..].split_first() else {
        return true;
    };

    let arguments: Vec<Argument> = arguments
        .iter()
        .map(|word| Argument {
            text: word.to_string(),
            is_open: false,
        })
        .collect();

    only_reads(name, &arguments)
}

fn git_only_reads(words: &[&str]) -> bool {
    let mut rest = words;

    let (name, arguments) = loop {
        let Some((&word, after)) = rest.split_first() else {
            return true;
        };

        rest = match word {
            "--help" | "--version" => return true,
            "-P" | "--no-pager" => after,
            "-C" | "--git-dir" | "--work-tree" => after.get(1..).unwrap_or_default(),
            _ if word.starts_with("--git-dir=") || word.starts_with("--work-tree=") => after,
            // `-c` may name a program to run, for one.
            _ if word.starts_with('-') => return false,
            _ => break (word, after),
        };
    };

    if GIT_READS.contains(&name) {
        return !gives_any(arguments, GIT_WRITES);
    }

    let Some(listing) = GIT_LISTINGS.iter().find(|listing| listing.name == name) else {
        return false;
    };

    let Some((first, others)) = arguments.split_first() else {
        return listing.bare;
    };

    let is_alone = |word: &&str| listing.alone.contains(word);

    arguments.iter().all(is_alone)
        || (listing.first.contains(first)
            && others
                .iter()
                .all(|word| !word.starts_with('-') || is_alone(word)))
}

fn awk_only_reads(words: &[&str]) -> bool {
    words.iter().all(|word| {
        // The value of a variable is no part of the program, unless it is put
        // there by the shell.
        if word.contains(UNKNOWN) {
            return false;
        }

        if word.starts_with('-') {
            return ["-F", "-v"].iter().any(|option| word.starts_with(option));
        }

        let program: String = word.chars().filter(|c| !c.is_whitespace()).collect();
        let program = program.replace("||", "");

        !program.contains("system(")
            && !program.contains(['|', '@'])
            && !(program.contains("print") && program.contains('>'))
    })
}

fn sed_only_reads(words: &[&str]) -> bool {
    const FLAGS: &str = "Enrsuz";

    let mut scripts: Vec<&str> = Vec::new();
    let mut operands: Vec<&str> = Vec::new();
    let mut words = words.iter();

    while let Some(word) = words.next() {
        let Some(letters) = word.strip_prefix('-').filter(|rest| !rest.is_empty()) else {
            operands.push(word);
            continue;
        };

        let (flags, has_script) = match letters.strip_suffix('e') {
            Some(flags) => (flags, true),
            None => (letters, false),
        };

        if !flags.chars().all(|flag| FLAGS.contains(flag)) {
            return false;
        }

        if has_script {
            scripts.extend(words.next());
        }
    }

    if scripts.is_empty() {
        scripts.extend(operands.first());
    }

    scripts.into_iter().all(sed_script_only_reads)
}

/// Whether a script is made of nothing but commands that print, skip and
/// substitute. `w` writes a file, `e` runs a command, and both may also stand
/// at the end of an `s`.
fn sed_script_only_reads(script: &str) -> bool {
    if script.contains(UNKNOWN) {
        return false;
    }

    let mut rest = script.trim_start_matches([' ', '\t', '\n', ';', '{', '}']);

    while !rest.is_empty() {
        let Some(command) = after_addresses(rest) else {
            return false;
        };

        let mut characters = command.chars();

        let after = match characters.next() {
            Some('s') => {
                let Some(after) = after_delimited(characters.as_str(), 2) else {
                    return false;
                };

                after.trim_start_matches(|flag: char| {
                    flag.is_ascii_digit() || "gpiImM".contains(flag)
                })
            }
            Some('y') => match after_delimited(characters.as_str(), 2) {
                Some(after) => after,
                None => return false,
            },
            Some(command) if "=dDgGhHlnNpPqQx".contains(command) => characters.as_str(),
            _ => return false,
        };

        let after = after.trim_start_matches([' ', '\t']);

        if !after.is_empty() && !after.starts_with(['\n', ';', '}']) {
            return false;
        }

        rest = after.trim_start_matches([' ', '\t', '\n', ';', '{', '}']);
    }

    true
}

/// What follows the lines a command is for: `1,$`, `/a/,/b/`, `2~3!`
fn after_addresses(script: &str) -> Option<&str> {
    let mut rest = script;

    loop {
        rest = match rest.chars().next()? {
            '/' => after_delimited(rest, 1)?,
            c if c.is_ascii_digit() || " \t$,~+!{".contains(c) => &rest[1..],
            _ => return Some(rest),
        };
    }
}

/// What follows `count` pieces of text, each ended by the character `script`
/// starts with.
fn after_delimited(script: &str, count: usize) -> Option<&str> {
    let delimiter = script.chars().next()?;
    let mut rest = &script[delimiter.len_utf8()..];
    let mut found = 0;

    while found < count {
        let mut characters = rest.chars();

        match characters.next()? {
            '\\' => {
                characters.next()?;
            }
            c if c == delimiter => found += 1,
            _ => {}
        }

        rest = characters.as_str();
    }

    Some(rest)
}
