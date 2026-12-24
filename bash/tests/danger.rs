//! Which scripts a person is warned of before they run.

use bash::Bash;
use common::testing::{indexes, Feeder};
use common::Language;
use serde_json::json;

const BINARIES: &[&str] = &[
    "apt",
    "awk",
    "cat",
    "cp",
    "date",
    "dd",
    "docker",
    "env",
    "find",
    "frobnicate",
    "git",
    "grep",
    "ls",
    "mkdir",
    "mv",
    "python3",
    "rm",
    "sed",
    "sh",
    "sort",
    "sudo",
    "tee",
    "timeout",
    "touch",
    "truncate",
    "uniq",
    "wc",
    "xargs",
];

fn check(scripts: &[&str], dangerous: bool) {
    let config = json!({
        "variables": {"HOME": "string", "UID": "integer"},
        "binaries": BINARIES,
        "directory": {"run.sh": "executable"},
    });

    let indexes = indexes([]);
    let parser = Bash.open(&config, indexes.clone()).unwrap();
    let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

    let mut wrong = Vec::new();

    for script in scripts {
        let outcome = feeder.feed(script);
        assert!(outcome.completed, "{script}: {}", outcome.describe(script));

        if feeder.parser().is_dangerous() != dangerous {
            wrong.push(script);
        }
    }

    assert!(wrong.is_empty(), "expected {dangerous}: {wrong:#?}");
}

#[test]
fn what_only_reads_is_harmless() {
    check(
        &[
            "ls -la | wc -l",
            "x=1; echo $x > /dev/null 2>&1",
            "git rev-list --count master..dev",
            "git log --oneline master..dev | wc -l",
            "git --no-pager -C .. diff --stat HEAD~1",
            "git branch",
            "git branch -a",
            "git branch --list 'feat*'",
            "git stash list",
            "git remote -v",
            "git config --get user.name",
            "git tag -l",
            "find . -name '*.rs' -exec wc -l {} +",
            "find . -type f | xargs -n 1 -I{} cat {}",
            "sort -rn numbers | uniq -c",
            "date +%F",
            "date -d yesterday +%F",
            "sed -n '1,5p' a",
            "sed -E 's/where/we/g; /^#/d' a",
            "awk '{ s += $1 } END { print s }' a",
            "awk '$1 > 5 || $2' a",
            "timeout 5 grep -r x .",
            "env LC_ALL=C sort a",
            "docker ps -a",
            "for f in *; do wc -l \"$f\"; done",
            "f() { cat \"$1\"; }; f a",
            "cat <(ls)",
            "cat < a",
            "command -v rm",
            "echo rm -rf /",
            "x=a; ls -l $x; cat \"b$x\"",
            "n=3; sed -n \"$((n + 1))p\" a",
            "x=a; find . -name \"a$x.rs\" -type f || true",
            "ls -l *.rs",
        ],
        false,
    );
}

#[test]
fn what_deletes_or_changes_is_not() {
    check(
        &[
            "rm a",
            "ls; rm -rf /; ls",
            "ls && mv a b",
            "cp a b",
            "touch a",
            "mkdir a",
            "ls | tee a",
            "dd if=a of=b",
            "truncate -s0 a",
            "kill 1",
            "echo a > b",
            "echo a >> b",
            "ls 2> b",
            "ls &> b",
            "echo $(rm a)",
            "echo \"$(echo $(rm a))\"",
            "cat <(rm a)",
            "(rm a)",
            "rm a & ls",
            "rm a | cat",
            "if rm a; then ls; fi",
            "if ls; then ls; else rm a; fi",
            "while rm a; do ls; done",
            "case a in a) rm a ;; esac",
            "f() { rm a; }",
            "find . -delete",
            "find . -name a -exec rm {} \\;",
            "find . -exec sh -c 'rm a' \\;",
            "find . '-del'ete",
            "find . -\\delete",
            "find . $'\\x2ddelete'",
            "x=-delete; find . $x",
            "x=\"b -delete\"; find a$x",
            "find . {-delete,-print}",
            "find . | xargs rm",
            "find . | xargs -a cat rm",
            "find . | xargs find",
            "sort -o a a",
            "sort -ro a a",
            "sort --outp=a a",
            "uniq a b",
            "uniq a +b",
            "uniq - b",
            "uniq -- a b",
            "find . -*",
            "x=y; find . -del$x",
            "x=y; find . \"-del$x\"",
            "x=y; sed \"s/a/$x/\" a",
            "x=y; awk \"{ $x }\" a",
            "x=y; git diff \"--o$x\"",
            "x=y; find . -exec cat$x {} +",
            "apt list -o a=b",
            "echo a > /dev/null\"x\"",
            "echo a > /dev/null\"$HOME\"",
            "echo a >/dev/null/../b",
            "sed -i s/a/b/ a",
            "sed -ni p a",
            "sed --in-place=x p a",
            "sed 's/a/b/w c' a",
            "sed '1e rm a' a",
            "sed 's/a/b/;w c' a",
            "sed -e p -e 'w c' a",
            "awk '{ print > \"b\" }' a",
            "awk 'BEGIN { system(\"rm a\") }'",
            "awk 'BEGIN { print | \"sh\" }'",
            "git push",
            "git stash",
            "git branch new",
            "git branch -D old",
            "git branch -v new",
            "git reset --hard",
            "git -c core.pager=sh log",
            "git diff --output=a",
            "git config user.name a",
            "docker rm a",
        ],
        true,
    );
}

#[test]
fn what_nobody_knows_is_not() {
    check(
        &[
            "frobnicate",
            "./run.sh",
            "python3 -c 'print(1)'",
            "sh -c ls",
            "sudo ls",
            "env PATH=. ls",
            "timeout 5 frobnicate",
        ],
        true,
    );
}

#[test]
fn a_new_script_starts_out_harmless() {
    check(&["rm a"], true);

    let config = json!({"binaries": ["rm", "ls"]});
    let indexes = indexes([]);
    let parser = Bash.open(&config, indexes.clone()).unwrap();
    let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

    feeder.feed("rm a");
    assert!(feeder.parser().is_dangerous());

    feeder.feed("ls a");
    assert!(!feeder.parser().is_dangerous());
}
