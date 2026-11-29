//! Each program's arguments, checked against its usage.
//!
//! A program gives its usage (most often its own `//!` doc, through [`doc`]) and gets its
//! arguments back from [`args`]:
//!
//! ```ignore
//! let args = cli::args(&cli::doc(include_str!("main.rs")));
//! let speedup: f32 = cli::value(&args, "--speedup").unwrap_or(1.0);
//! ```
//!
//! - `-h` or `--help` prints the usage and ends the program.
//! - An argument that starts with `--` and that the usage does not name is refused: the program
//!   says so and ends (code 2), and runs nothing. So a typo, or a flag of another program, is not
//!   silently ignored, and every flag a program reads has to be in its usage.
//! - [`value`] refuses a value that does not parse, where `.parse().ok()` would quietly fall back
//!   to the default.
//!
//! A bare `--` ends the check: what follows is passed on to another program. A word with one dash
//! (`-35.2`, a value) is not checked.

use std::str::FromStr;

/// What the check of the arguments says to do.
#[derive(Debug, PartialEq)]
pub enum Checked {
    /// Run, with these arguments.
    Run,
    /// Print the usage and stop.
    Help,
}

/// The `//!` lines of a source file, without the `//!` (and without the fences of a code
/// block): the usage that a program's doc already is.
pub fn doc(source: &str) -> String {
    let mut out = vec![];
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("//!") else {
            if out.is_empty() && (line.starts_with("#!") || line.trim().is_empty()) {
                continue;
            }
            break;
        };
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        if rest.trim_start().starts_with("```") {
            continue;
        }
        out.push(rest.to_string());
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// The flags a usage names: each `--word` in it.
pub fn flags(usage: &str) -> Vec<String> {
    let mut found = vec![];
    let b = usage.as_bytes();
    let mut i = 0;
    while i + 2 < b.len() {
        let starts = b[i] == b'-' && b[i + 1] == b'-' && (i == 0 || !is_word(b[i - 1]) && b[i - 1] != b'-');
        if starts && is_word(b[i + 2]) {
            let mut j = i + 2;
            while j < b.len() && (is_word(b[j]) || (b[j] == b'-' && j + 1 < b.len() && is_word(b[j + 1]))) {
                j += 1;
            }
            let f = usage[i..j].to_string();
            if !found.contains(&f) {
                found.push(f);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    found
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Checks `words` (the arguments, without the program's name) against `usage`.
pub fn check(words: &[String], usage: &str) -> Result<Checked, String> {
    let mut known = flags(usage);
    // Every program takes --help, named in its usage or not.
    if !known.iter().any(|k| k == "--help") {
        known.push("--help".into());
    }
    for w in words {
        if w == "--" {
            break;
        }
        if w == "-h" || w == "--help" {
            return Ok(Checked::Help);
        }
        if let Some(name) = w.strip_prefix("--").map(|n| n.split('=').next().unwrap_or(n)) {
            let flag = format!("--{name}");
            if !known.contains(&flag) {
                return Err(match nearest(&flag, &known) {
                    Some(n) => format!("unknown argument {flag} (did you mean {n}?)"),
                    None => format!("unknown argument {flag}"),
                });
            }
        }
    }
    Ok(Checked::Run)
}

/// The known flag nearest `flag`, if one is near enough to be what was meant.
fn nearest<'a>(flag: &str, known: &'a [String]) -> Option<&'a str> {
    known
        .iter()
        .map(|k| (distance(flag, k), k))
        .filter(|(d, k)| *d <= 2.max(k.len() / 4))
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k.as_str())
}

/// The edit distance between two words.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut last = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let here = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(last + usize::from(a[i - 1] != b[j - 1]));
            last = here;
        }
    }
    row[b.len()]
}

/// The program's name, as it was run.
fn program(args: &[String]) -> String {
    args.first()
        .and_then(|p| std::path::Path::new(p).file_name())
        .map_or("the program".into(), |n| n.to_string_lossy().into_owned())
}

/// The program's arguments (its name first, as `std::env::args`), checked against `usage`: prints
/// the usage and ends for `--help`, and refuses (code 2) an argument the usage does not name.
pub fn args(usage: &str) -> Vec<String> {
    command(std::env::args().collect(), usage)
}

/// The same for the words of a subcommand: `args[0]` is its name for the messages (`towers
/// games`), and the rest are checked against the subcommand's own usage.
pub fn command(args: Vec<String>, usage: &str) -> Vec<String> {
    match check(&args[1.min(args.len())..], usage) {
        Ok(Checked::Run) => args,
        Ok(Checked::Help) => {
            println!("{usage}");
            std::process::exit(0);
        }
        Err(e) => {
            let me = program(&args);
            eprintln!("{me}: {e}; `{me} --help` lists the arguments");
            std::process::exit(2);
        }
    }
}

/// The value after `name` in `args`, parsed. `None` if `name` is not there; a missing or bad value
/// ends the program (code 2) instead of falling back to the default.
pub fn value<T: FromStr>(args: &[String], name: &str) -> Option<T>
where
    T::Err: std::fmt::Display,
{
    parse(args, name).unwrap_or_else(|e| {
        eprintln!("{}: {e}", program(args));
        std::process::exit(2);
    })
}

/// The value after `name` in `args`, parsed: `Ok(None)` if `name` is not there.
pub fn parse<T: FromStr>(args: &[String], name: &str) -> Result<Option<T>, String>
where
    T::Err: std::fmt::Display,
{
    let Some(i) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    let v = args.get(i + 1).filter(|v| !v.starts_with("--")).ok_or(format!("{name} wants a value"))?;
    v.parse().map(Some).map_err(|e| format!("{name} {v}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USAGE: &str = "The server: `server [--speedup N] [--blue computer|person]`.\n\n`--record DIR`: \
                         the flight recorder.";

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_flags_of_a_usage_are_each_double_dashed_word_in_it() {
        assert_eq!(flags(USAGE), ["--speedup", "--blue", "--record"]);
        assert_eq!(flags("a --two-words flag, and --x."), ["--two-words", "--x"]);
        assert!(flags("a range 1--5, and a -- alone").is_empty());
    }

    #[test]
    fn help_is_asked_for_with_either_spelling_anywhere() {
        assert_eq!(check(&words("--help"), USAGE), Ok(Checked::Help));
        assert_eq!(check(&words("--speedup 10 -h"), USAGE), Ok(Checked::Help));
    }

    #[test]
    fn the_flags_that_the_usage_names_run() {
        assert_eq!(check(&words("--speedup 10 --blue person --record out"), USAGE), Ok(Checked::Run));
        assert_eq!(check(&words("--speedup=10"), USAGE), Ok(Checked::Run));
        assert_eq!(check(&[], USAGE), Ok(Checked::Run));
    }

    #[test]
    fn a_flag_that_the_usage_does_not_name_is_refused_with_the_nearest_one() {
        assert_eq!(
            check(&words("--speedpu 10"), USAGE),
            Err("unknown argument --speedpu (did you mean --speedup?)".into())
        );
        assert_eq!(check(&words("--colour red"), USAGE), Err("unknown argument --colour".into()));
        assert_eq!(check(&words("--hepl"), USAGE), Err("unknown argument --hepl (did you mean --help?)".into()));
    }

    #[test]
    fn values_and_what_follows_a_bare_double_dash_are_not_checked() {
        assert_eq!(check(&words("--speedup -3 file.txt"), USAGE), Ok(Checked::Run));
        assert_eq!(check(&words("-- --anything --help"), USAGE), Ok(Checked::Run));
    }

    #[test]
    fn the_doc_of_a_source_file_is_its_usage() {
        let source = "#![allow(x)]\n//! The tool.\n//!\n//! ```text\n//! tool --go\n//! ```\n\nuse std;\n//! not this";
        assert_eq!(doc(source), "The tool.\n\ntool --go");
    }

    #[test]
    fn a_value_parses_or_says_why_not() {
        let args = words("prog --speedup 10 --seats x --record");
        assert_eq!(parse::<f32>(&args, "--speedup"), Ok(Some(10.0)));
        assert_eq!(parse::<f32>(&args, "--warmup"), Ok(None));
        assert_eq!(parse::<u16>(&args, "--seats"), Err("--seats x: invalid digit found in string".into()));
        assert_eq!(parse::<String>(&args, "--record"), Err("--record wants a value".into()));
    }
}
