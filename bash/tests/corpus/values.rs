//! A value, where it comes from, and where it is used.
//!
//! Scripts are put together from four lists: how `x` gets its value, what is
//! asked about it, what it is used for, and what happens around that. Most of
//! them are refused, as they should be. Each one the parser lets through has to
//! run whatever it is given, with nothing excused.
//!
//! There are a few hundred thousand, of which `RANDOM_SEED` picks some and
//! `RANDOM_VALUES` says how many.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use bash::{system, Bash};
use common::testing::{indexes, Feeder};
use common::Language;

use crate::random::Chance;
use crate::sandbox::{Sandbox, HOSTILE};

const VALUES: &[&str] = &[
    "x=5",
    "x=0",
    "x=-3",
    "x=08",
    "x=",
    "x=a",
    "x=$HOME",
    "x=$RETRIES",
    "x=$(echo -3)",
    "x=$(echo a)",
    "x=$(wc -l < notes.txt)",
    "x=$(wc -l < missing.txt)",
    "x=$(ls | wc -l)",
    "x=$(grep -c zzz notes.txt)",
    "x=$(cat numbers.txt)",
    "read -r x",
    "x=$1",
    "x=$2",
    "x=${1:-5}",
    "x=${2:-0}",
    "x=$((3 - 7))",
    "x=$((RETRIES - 1))",
    "x=$((RETRIES * 2 - 9))",
    "x=$#",
    "x=${#1}",
    "x=$?",
    "((x = 4))",
    "((x = -4))",
    "((x = $# - 2))",
    "x=4; ((x -= 2))",
    "x=2; ((x -= 1 + 3))",
    "x=1; x=$((x - 1))",
    "x=1; ((x--))",
    "x=3; ((x /= 4))",
    "x=2; ((x *= -1))",
    "x=6; x=$((x > 9 ? 1 : 0))",
    "x=5; x=$((!x))",
    "x=5; x=$((~x))",
    "x=5; x=$((x % 5))",
    "x=5; x=$((-x))",
    "x=5; x=$((x - 1 * 9))",
    "x=5; x=$((x - 1 + 2))",
    "declare -i x=3",
    "printf -v x '%d' 0",
    "for x in 1 0 -1; do :; done",
    "for x in $(seq 2); do :; done",
    "for x in $(cat numbers.txt); do :; done",
    "x=1; if [ -f missing ]; then x=0; fi",
    "x=1; [ -f notes.txt ] && x=0",
    "x=$(($1 + 1))",
    "x=7; readonly x",
];

/// Whatever fails to answer is not a number, or not that kind of one.
const CHECKS: &[&str] = &[
    "",
    "",
    "",
    "[[ $x =~ ^[0-9]+$ ]] || exit 0; ",
    "[[ $x =~ ^[0-9]{1,3}$ ]] || exit 0; ",
    "[[ $x =~ ^(0|[1-9][0-9]{0,8})$ ]] || exit 0; ",
    "[[ $x =~ ^-?(0|[1-9][0-9]{0,8})$ ]] || exit 0; ",
    "if [[ ! $x =~ ^[1-9][0-9]{0,8}$ ]]; then exit 0; fi; ",
    "if [[ -z $x || ! $x =~ ^[1-9]$ ]]; then exit 0; fi; ",
    "[[ $x =~ ^[0-9]+$ && $x -gt 0 ]] || exit 0; ",
    "[ -n \"$x\" ] || exit 0; ",
    "[ -z \"$x\" ] && exit 0; ",
    "((x > 0)) || exit 0; ",
    "((x)) || exit 0; ",
    "((x < 1)) && exit 0; ",
    "((x != 0)) || exit 0; ",
    "[[ $x -ge 0 ]] || exit 0; ",
    "[ \"$x\" -ne 0 ] || exit 0; ",
    "[ \"$x\" -gt 0 ] && ",
    "[ \"$x\" -le 0 ] || ",
    "((x == 0)) || ",
    "! ((x < 0)) && ",
];

const USES: &[&str] = &[
    ": $((x))",
    ": $(($x + 1))",
    ": $((1-$x))",
    ": $((y-$x))",
    ": $((y -$x))",
    ": $((y-${x}))",
    ": $((y-$((x))))",
    ": $((y - $x))",
    ": $((y-x-$y))",
    ": $((-$x)) $((x + $x))",
    ": $((9 / x))",
    ": $((9 % $x))",
    ": $((9 / (x + 1)))",
    ": $((9 / ${x:-1}))",
    ": $((10#$x))",
    ": $((2 ** x))",
    ": \"${a[x]}\"",
    ": \"${a[$x]}\"",
    ": \"${a[x - 1]}\"",
    ": \"${a[x * 2 % 3]}\"",
    ": $((a[x] + 1))",
    "a[x]=1",
    "a[$x]=1",
    "a+=($x); : \"${a[-1]}\"",
    "b=($x); : \"${b[-1]}\"",
    "b=($x); : \"$((b[0] + 1))\"",
    "m[$x]=1",
    ": \"${m[$x]:-}\"",
    "[ \"$x\" -gt 1 ]",
    "[ $x -gt 1 ]",
    "[[ $x -gt 1 ]]",
    "[ \"${x:-0}\" -gt 1 ]",
    "((x++))",
    "((x += 2)); ((x <<= 1))",
    "((x /= 2))",
    "((y /= x))",
    "((x > 1 ? x : 9 / x))",
    "for ((k = x; k < 3; k++)); do : \"${a[k]}\"; done",
    "for k in $x; do : $((k + 1)); done",
    "for ((k = 0; k < x && k < 9; k++)); do : $((k % x)); done",
    "(exit $x)",
    "(exit \"$x\")",
    "shift \"$x\"",
    "twice \"$x\"",
    "ratio $x \"$x\"",
    ": \"${HOME:x:2}\"",
    ": $((${x:-4} + 1))",
    "z=$x; : $((9 / z))",
    "z=$((x + 1)); : $((9 / z)) \"${a[z]}\"",
    "x=$((x + 1)); : \"${a[x]}\"",
    "x=$((x + 1)); : $((9 / x))",
    "x=$((9 / x))",
    "z=$((x++)); : $((9 / (z * z + 1)))",
    "z=$((--x)); x=$z",
    "z=$((++x)); : $((y-$z))",
    "twice $((x++))",
    "ratio $((--x)) $((x++))",
    "for x in $((x++)) $((--x)); do :; done",
    "e+=($((x--)) $((++x)))",
    "x=$((3 % $x))",
    "((x = 7 % x))",
    "x=$((a[x]))",
    "x=${a[x]:-0}",
    "x=$(echo $((9 / x)))",
    "read -r -p \"$((9 / x))\" x",
    "printf -v x '%d' $((9 / x))",
    "for x in $((9 / x)) 0; do :; done",
    "change $((9 / x))",
    "e+=(z $((e[0])))",
    "for k in \"${e[@]}\"; do : $((k + 1)); done; e+=($x z)",
    "e+=($((e[0]))); e+=($x)",
    ": $((${#x} - 1)) $((9 / ${#x}))",
    ": {1..3} $(seq 1 $x | head -n 3)",
    "for k in $(seq \"$x\"); do : $((9 / k)); done",
];

/// What a loop may do to `x` before it comes round again.
const CHANGES: &[&str] = &[
    ":",
    "x=0",
    "x=-9",
    "x=a",
    "x=",
    "x=7",
    "x=$((x - 1))",
    "x=$((x + 1))",
    "((x--))",
    "((x -= 5))",
    "read -r x",
    "x=$1",
    "for x in 3 0; do :; done",
    "change",
];

const PLACES: &[&str] = &[
    "VALUE; CHECK USE",
    "VALUE; CHECK USE; CHANGE; USE",
    "VALUE; CHECK for i in 1 2 3; do USE; CHANGE; done",
    "VALUE; CHECK for i in 1 2 3; do CHANGE; USE; done",
    "VALUE; for i in 1 2 3; do CHECK USE; CHANGE; done",
    "VALUE; for i in 1 2 3; do CHANGE; CHECK USE; done",
    "VALUE; CHECK for i in 1 2 3; do if ((i == 2)); then CHANGE; continue; fi; USE; done",
    "VALUE; CHECK for i in 1 2 3; do CHANGE; if ((i == 2)); then break; fi; done; USE",
    "VALUE; CHECK if [ -f missing ]; then :; else CHANGE; fi; USE",
    "VALUE; CHECK for i in 1 2; do (CHANGE); for j in 1 2; do USE; done; CHANGE; done",
    "VALUE; CHECK for ((i = 0; i < 3; i++)); do for j in 1; do CHANGE; done; USE; done",
    "VALUE; i=0; while CHECK USE; ((i++ < 3)); do CHANGE; done",
    "VALUE; CHECK i=0; until ((i++ > 3)); do USE; CHANGE; done; USE",
    "VALUE; CHECK echo 1 | while read -r l; do USE; CHANGE; done; USE",
    "f() { CHANGE; }; VALUE; CHECK f; USE",
    "f() { USE; }; VALUE; CHECK f; CHANGE; f",
    "f() { local x=$1; CHECK USE; CHANGE; USE; }; VALUE; f 5; f -2; f 0",
    "f() { local x=${2:-3}; for i in 1 2; do CHECK USE; CHANGE; done; }; f a 5; f; f a 0",
    "f() { for i in 1 2; do CHECK USE; return; done; }; x=5; f; CHANGE; USE",
    "case $HOME in a) VALUE ;; *) VALUE ;; esac; CHECK USE",
];

/// What the others make use of.
const BEFORE: &str = concat!(
    "y=2; a=(1 2 3); e=(); declare -A m=([a]=1); ",
    "twice() { : $(($1 * 2)); }; ratio() { : $(($1 / $2)); }; ",
    "x=1; change() { x=$((x - 3)); }; "
);

pub fn check(seed: u64, count: u64) {
    let next = AtomicUsize::new(0);
    let failures: Mutex<Vec<String>> = Mutex::default();
    let accepted = AtomicUsize::new(0);

    let lists = [VALUES, CHECKS, USES, CHANGES, PLACES, &[BEFORE]];
    let indexes = indexes(lists.concat());

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let sandbox = Sandbox::new().unwrap();

                let mut config =
                    system::discover_in(sandbox.environment(), &sandbox.work()).unwrap();
                config["arguments"] = 2.into();

                let parser = Bash.open(&config, indexes.clone()).unwrap();
                let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

                loop {
                    let number = next.fetch_add(1, Ordering::Relaxed) as u64;

                    if number >= count {
                        break;
                    }

                    let mut chance = Chance(seed.wrapping_mul(1_000_003) + number + 1);
                    let script = write(&mut chance);

                    if !feeder.feed(&script).completed {
                        continue;
                    }

                    accepted.fetch_add(1, Ordering::Relaxed);

                    for input in HOSTILE {
                        if let Err(complaint) = sandbox.check(&script, *input) {
                            let mut failures = failures.lock().unwrap();
                            failures.push(format!("{script}\n  {input:?}\n  => {complaint}"));

                            break;
                        }
                    }
                }
            });
        }
    });

    let failures = failures.into_inner().unwrap();
    let accepted = accepted.into_inner() as u64;

    println!("{accepted} of {count} scripts are permitted");

    assert!(
        failures.is_empty(),
        "{} failures\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );

    assert!(accepted * 12 > count, "hardly any of them is permitted");
}

fn write(chance: &mut Chance) -> String {
    let mut pick = |list: &[&'static str]| list[chance.below(list.len())];

    let place = pick(PLACES);
    let script = place
        .replace("VALUE", pick(VALUES))
        .replace("CHECK ", pick(CHECKS))
        .replace("USE", pick(USES))
        .replace("CHANGE", pick(CHANGES));

    // A function of its own can only be called if it is defined.
    let before = match script.contains("change") {
        true => BEFORE,
        false => BEFORE.split("x=1;").next().unwrap(),
    };

    format!("{before}{script}")
}
