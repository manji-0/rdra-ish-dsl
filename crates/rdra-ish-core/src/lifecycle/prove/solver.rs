//! The solver the prover talks to: an SMT-LIB 2 session that takes commands and returns
//! what they print. `Z3` runs `z3 -in` as a child process and keeps it for the whole proof,
//! so scopes (`push` / `pop`) replace process starts.
//!
//! Each batch of commands a session sends ends in an echo of the batch's own number, and the
//! session takes for a batch only the lines z3 prints before that number. A marker with
//! another number, a `check-sat` that prints other than one answer, a line printed for a batch
//! that asks for none, and a session used after an error are each a `SolverError`, so no line
//! is read for a command that did not print it (docs/theory/z3.md, "The answer reader").
//!
//! With `RDRA_ISH_SMT_DUMP=DIR` each session also writes what it sends and what z3 prints to
//! a file of its own in `DIR`, which `scripts/smt-replay.py` replays with cvc5 in CI
//! (docs/theory/z3.md, "A second solver in CI"). Unset, a session reads the variable once,
//! when it starts.

use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::smt::{Command as Smt, Opt, Script};

/// A solver failure: the process died or answered with an error. Not a verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolverError(pub String);

impl std::fmt::Display for SolverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SolverError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sat {
    Sat,
    Unsat,
    /// The solver gave up: it reached its resource limit, or a quantifier it could not decide.
    Unknown,
}

/// An SMT-LIB 2 session.
pub trait Solver {
    /// Runs `commands` and returns the lines they print. A line the solver prints as
    /// `(error ...)` is an `Err`.
    fn exec(&mut self, commands: &str) -> Result<Vec<String>, SolverError>;

    /// Runs `commands`, which ask for no output (declarations, assertions, scopes): a line
    /// printed for them is a `SolverError`, since no command of the batch asked for it.
    fn run(&mut self, commands: &str) -> Result<(), SolverError> {
        silent(&self.exec(commands)?)
    }

    /// `check-sat`, which gives up once it has spent `rlimit` of z3's resource units
    /// (`check_sat_under`).
    fn check_sat(&mut self, rlimit: u32) -> Result<Sat, SolverError> {
        self.check_sat_under(&[], rlimit)
    }

    /// `check-sat` with the literals `under`, by name, taken as true for this check only,
    /// which gives up once it has spent `rlimit` of z3's resource units. The limit holds for
    /// this check only: z3 5.1.0 also holds a `push` to a limit left set, and a `push` that runs
    /// out is an error. The check is a batch of its own, and its answer is the one line that
    /// batch prints (`answer`).
    fn check_sat_under(&mut self, under: &[String], rlimit: u32) -> Result<Sat, SolverError> {
        answer(&self.exec(check(under, rlimit).line())?)
    }

    /// The literals of `under`, by index, that z3 used for the `unsat` it has just answered to
    /// `check_sat_under(under, ..)`: the check is `unsat` under them alone.
    fn unsat_core(&mut self, under: &[String]) -> Result<Vec<usize>, SolverError> {
        core(&self.exec(&Smt::GetUnsatCore.to_string())?, under)
    }
}

/// The batch `Solver::check_sat_under` sends.
fn check(under: &[String], rlimit: u32) -> Script {
    Script::from([
        Smt::SetOption(Opt::Rlimit(rlimit)),
        match under {
            [] => Smt::CheckSat,
            under => Smt::CheckSatAssuming(under.to_vec()),
        },
        Smt::SetOption(Opt::Rlimit(0)),
    ])
}

/// The literals of `under`, by index, that a `get-unsat-core` batch printed: one list, each of
/// its names one that was assumed. Anything else is a `SolverError`.
fn core(out: &[String], under: &[String]) -> Result<Vec<usize>, SolverError> {
    let text = out.join(" ");
    let refuse = || SolverError(format!("unexpected unsat core: {text}"));
    let Some(Sexp::List(names)) = Sexp::parse(&text) else {
        return Err(refuse());
    };
    names
        .iter()
        .map(|name| match name {
            Sexp::Atom(name) => under.iter().position(|u| u == name).ok_or_else(refuse),
            Sexp::List(_) => Err(refuse()),
        })
        .collect()
}

/// What `Solver::run` takes of a batch's output: no line.
fn silent(out: &[String]) -> Result<(), SolverError> {
    match out {
        [] => Ok(()),
        out => Err(SolverError(format!(
            "z3 printed {} line(s) for commands that ask for none: {}",
            out.len(),
            out.join(" | ")
        ))),
    }
}

/// The answer of a `check-sat` batch, given every line it printed: exactly one, and one of
/// the four answers. No line, or a second one, is a `SolverError`, so a line that belongs to
/// another command is never read as this check's answer.
pub(crate) fn answer(out: &[String]) -> Result<Sat, SolverError> {
    let line = match out {
        [line] => line.trim(),
        [] => "(nothing)",
        _ => {
            return Err(SolverError(format!(
                "a check-sat printed {} lines: {}",
                out.len(),
                out.join(" | ")
            )))
        }
    };
    match line {
        "sat" => Ok(Sat::Sat),
        "unsat" => Ok(Sat::Unsat),
        "unknown" | "timeout" => Ok(Sat::Unknown),
        other => Err(SolverError(format!("unexpected check-sat answer: {other}"))),
    }
}

/// `z3 -in` as a child process.
pub struct Z3 {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// The session's transcript, under `RDRA_ISH_SMT_DUMP`.
    tape: Option<BufWriter<File>>,
    /// The number of the next batch, from 0: the one its marker echoes.
    batch: u64,
    /// The error that ended the session, if one did: every later `exec` returns an error
    /// and sends nothing.
    failed: Option<SolverError>,
    /// A planted fault of the reader, for the tests that show the checks catch it.
    #[cfg(test)]
    plant: Option<Plant>,
}

/// Opens the line z3 echoes after every batch of commands: `@@rdra-ish-done <n>@@` for
/// batch `n`, so a reader knows where that batch's output ends and that it is that batch's.
const MARK: &str = "@@rdra-ish-done";

/// The env variable naming a directory where every z3 session writes its transcript: each
/// batch of commands as sent, then each line z3 printed for it after `;; > `, then
/// `;; end <n>`, `n` the number of the marker read for it (`;; end` alone when the batch
/// failed before its marker). The file is `<pid>-<n>.smt2`, one per session. It is for CI's
/// second-solver replay (`scripts/smt-replay.py`), which checks that the numbers run 0, 1, 2,
/// ... and that each `check-sat` batch holds one answer; no user run sets it.
pub const SMT_DUMP_ENV: &str = "RDRA_ISH_SMT_DUMP";

/// Sessions this process started, for the transcript's file name.
static SESSIONS: AtomicUsize = AtomicUsize::new(0);

/// A new transcript file when `RDRA_ISH_SMT_DUMP` is set.
fn tape() -> Result<Option<BufWriter<File>>, SolverError> {
    let Some(dir) = std::env::var_os(SMT_DUMP_ENV) else {
        return Ok(None);
    };
    let dir = Path::new(&dir);
    let n = SESSIONS.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{}-{n}.smt2", std::process::id()));
    std::fs::create_dir_all(dir)
        .and_then(|()| File::create_new(&path))
        .map(|f| Some(BufWriter::new(f)))
        .map_err(|e| SolverError(format!("cannot write {}: {e}", path.display())))
}

impl Z3 {
    pub fn start(binary: &Path) -> Result<Z3, SolverError> {
        let mut child = Command::new(binary)
            .args(["-in", "-smt2"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| SolverError(format!("cannot start {}: {e}", binary.display())))?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        Ok(Z3 {
            child,
            stdin,
            stdout,
            tape: tape()?,
            batch: 0,
            failed: None,
            #[cfg(test)]
            plant: None,
        })
    }

    /// The `z3 --version` line, for the report.
    pub fn version(binary: &Path) -> Result<String, SolverError> {
        let out = Command::new(binary)
            .arg("--version")
            .output()
            .map_err(|e| SolverError(format!("cannot run {}: {e}", binary.display())))?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
}

impl Solver for Z3 {
    fn exec(&mut self, commands: &str) -> Result<Vec<String>, SolverError> {
        if let Some(e) = &self.failed {
            return Err(SolverError(format!("z3 session used after an error: {e}")));
        }
        let n = self.batch;
        self.batch += 1;
        let out = self.send(commands, n);
        if let Err(e) = &out {
            self.failed = Some(e.clone());
        }
        if self.tape.is_some() {
            let (lines, read) = match &out {
                Ok(lines) => (lines.as_slice(), Some(n)),
                Err(e) => (std::slice::from_ref(&e.0), None),
            };
            self.record(commands, lines, read)?;
        }
        out
    }

    fn run(&mut self, commands: &str) -> Result<(), SolverError> {
        let out = self.exec(commands).and_then(|out| silent(&out));
        self.fail_on(out)
    }

    fn check_sat_under(&mut self, under: &[String], rlimit: u32) -> Result<Sat, SolverError> {
        let out = self
            .exec(check(under, rlimit).line())
            .and_then(|out| answer(&out));
        self.fail_on(out)
    }

    fn unsat_core(&mut self, under: &[String]) -> Result<Vec<usize>, SolverError> {
        let out = self
            .exec(&Smt::GetUnsatCore.to_string())
            .and_then(|out| core(&out, under));
        self.fail_on(out)
    }
}

impl Z3 {
    /// Writes one batch and what z3 printed for it (or the error that ended it) to the
    /// transcript, with the number of the marker read for it, flushed, so a process that exits
    /// without dropping the session loses none.
    fn record(
        &mut self,
        commands: &str,
        out: &[String],
        read: Option<u64>,
    ) -> Result<(), SolverError> {
        let Some(tape) = &mut self.tape else {
            return Ok(());
        };
        let io = |e: std::io::Error| SolverError(format!("smt dump: {e}"));
        writeln!(tape, "{commands}").map_err(io)?;
        for l in out {
            writeln!(tape, ";; > {l}").map_err(io)?;
        }
        match read {
            Some(n) => writeln!(tape, ";; end {n}").map_err(io)?,
            None => writeln!(tape, ";; end").map_err(io)?,
        }
        tape.flush().map_err(io)
    }

    /// Sends `commands` as batch `n` and reads what z3 prints for them, up to its marker.
    fn send(&mut self, commands: &str, n: u64) -> Result<Vec<String>, SolverError> {
        let io = |e: std::io::Error| SolverError(format!("z3 i/o: {e}"));
        #[cfg(test)]
        let late = match self.plant {
            Some(Plant::LateLine(k)) if k == n => "\n(echo \"unsat\")",
            _ => "",
        };
        #[cfg(not(test))]
        let late = "";
        writeln!(self.stdin, "{commands}\n(echo \"{MARK} {n}@@\"){late}").map_err(io)?;
        self.stdin.flush().map_err(io)?;
        #[cfg(test)]
        if self.plant == Some(Plant::Unread(n)) {
            return Ok(Vec::new());
        }
        read_batch(&mut self.stdout, n)
    }

    /// `out`, having ended the session when it is an error.
    fn fail_on<T>(&mut self, out: Result<T, SolverError>) -> Result<T, SolverError> {
        if let Err(e) = &out {
            self.failed.get_or_insert_with(|| e.clone());
        }
        out
    }

    /// Plants `plant` in the session's reader.
    #[cfg(test)]
    pub(crate) fn plant(&mut self, plant: Plant) {
        self.plant = Some(plant);
    }
}

/// A planted fault of `Z3`'s reader or of z3's output, for the tests that show the checks
/// catch it.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plant {
    /// Batch `n` is sent and its output left in the pipe, as a reader that takes a line for
    /// a batch without reading up to its marker leaves it: every later batch would read the
    /// output of the one before.
    Unread(u64),
    /// z3 prints a stray `unsat` after batch `n`'s marker, which a reader that reads up to a
    /// marker alone takes for the next batch's first line (the next check's answer).
    LateLine(u64),
}

/// The lines z3 printed for batch `n`, read from `stdout` up to the line
/// `@@rdra-ish-done <n>@@`. A marker with any other number means the lines before it belong to
/// another batch (one left unread, or output out of order), so it is a `SolverError`, as are an
/// `(error ...)` line and the end of `stdout`.
fn read_batch(stdout: &mut impl BufRead, n: u64) -> Result<Vec<String>, SolverError> {
    let io = |e: std::io::Error| SolverError(format!("z3 i/o: {e}"));
    let mut out = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        if stdout.read_line(&mut line).map_err(io)? == 0 {
            return Err(SolverError("z3 exited before answering".to_string()));
        }
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix(MARK) {
            let id = rest.strip_prefix(' ').and_then(|r| r.strip_suffix("@@"));
            return match id.and_then(|id| id.parse::<u64>().ok()) {
                Some(id) if id == n => Ok(out),
                _ => Err(SolverError(format!(
                    "z3's output for batch {n} ends at another batch's marker, {l}, after {} \
                     line(s): those lines belong to another batch",
                    out.len()
                ))),
            };
        }
        if l.starts_with("(error") {
            return Err(SolverError(format!("z3: {l}")));
        }
        out.push(l.to_string());
    }
}

impl Drop for Z3 {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "(exit)");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A parsed S-expression: what `get-value` prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

impl Sexp {
    pub(crate) fn parse(text: &str) -> Option<Sexp> {
        let mut tokens = Vec::new();
        let mut cur = String::new();
        let mut quoted = false;
        for c in text.chars() {
            match c {
                '|' => {
                    quoted = !quoted;
                    cur.push(c);
                }
                '(' | ')' if !quoted => {
                    if !cur.is_empty() {
                        tokens.push(std::mem::take(&mut cur));
                    }
                    tokens.push(c.to_string());
                }
                c if c.is_whitespace() && !quoted => {
                    if !cur.is_empty() {
                        tokens.push(std::mem::take(&mut cur));
                    }
                }
                c => cur.push(c),
            }
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }
        let mut at = 0;
        let sexp = Self::read(&tokens, &mut at)?;
        (at == tokens.len()).then_some(sexp)
    }

    fn read(tokens: &[String], at: &mut usize) -> Option<Sexp> {
        let token = tokens.get(*at)?;
        *at += 1;
        match token.as_str() {
            "(" => {
                let mut items = Vec::new();
                loop {
                    if tokens.get(*at)? == ")" {
                        *at += 1;
                        return Some(Sexp::List(items));
                    }
                    items.push(Self::read(tokens, at)?);
                }
            }
            ")" => None,
            atom => Some(Sexp::Atom(atom.to_string())),
        }
    }

    /// An integer, written `5` or `(- 5)`.
    pub(crate) fn int(&self) -> Option<i64> {
        match self {
            Sexp::Atom(a) => a.parse().ok(),
            Sexp::List(items) => match &items[..] {
                [Sexp::Atom(minus), n] if minus == "-" => n.int().map(|n| -n),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{answer, read_batch, Sat, Sexp, Solver, SolverError};
    use std::io::Cursor;

    fn read(out: &str, n: u64) -> Result<Vec<String>, SolverError> {
        read_batch(&mut Cursor::new(out.as_bytes()), n)
    }

    /// An unsat core names assumed literals and nothing else, in one list.
    #[test]
    fn a_core_names_only_what_was_assumed() {
        let under = ["act3", "act12"].map(String::from);
        let read = |out: &[&str]| {
            let out: Vec<String> = out.iter().map(|l| l.to_string()).collect();
            super::core(&out, &under)
        };
        assert_eq!(read(&["(act12 act3)"]), Ok(vec![1, 0]));
        assert_eq!(read(&["()"]), Ok(vec![]));
        for bad in [&["(act1)"][..], &["unsat"], &[], &["((act3))"]] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
    }

    /// A batch's lines are those before its own marker; a marker of another batch, a
    /// malformed one, an `(error` line and the end of the output are errors, each with the
    /// lines before it left unread as an answer.
    #[test]
    fn a_batch_reads_up_to_its_own_marker_and_no_other() {
        assert_eq!(
            read("unsat\n@@rdra-ish-done 4@@\n", 4),
            Ok(vec!["unsat".into()])
        );
        assert_eq!(read("@@rdra-ish-done 0@@\nsat\n", 0), Ok(vec![]));
        // The marker of the batch before: its output was left unread.
        let stale = read("sat\n@@rdra-ish-done 3@@\nunsat\n@@rdra-ish-done 4@@\n", 4);
        assert!(stale
            .unwrap_err()
            .0
            .contains("another batch's marker, @@rdra-ish-done 3@@"));
        // A later batch's marker, and markers with no number or a stray suffix.
        for bad in [
            "@@rdra-ish-done 5@@",
            "@@rdra-ish-done@@",
            "@@rdra-ish-done 4@@x",
        ] {
            let e = read(&format!("unsat\n{bad}\n"), 4).unwrap_err();
            assert!(e.0.contains("another batch's marker"), "{bad}: {e}");
        }
        assert!(read("(error \"line 1\")\n@@rdra-ish-done 0@@\n", 0)
            .unwrap_err()
            .0
            .starts_with("z3: (error"));
        assert_eq!(
            read("unsat\n", 0),
            Err(SolverError("z3 exited before answering".into()))
        );
    }

    /// A check's answer is the one line its batch printed: none, two, or another word is an
    /// error, never an answer.
    #[test]
    fn a_check_takes_exactly_one_answer() {
        let lines = |ls: &[&str]| ls.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        assert_eq!(answer(&lines(&["sat"])), Ok(Sat::Sat));
        assert_eq!(answer(&lines(&["unsat"])), Ok(Sat::Unsat));
        assert_eq!(answer(&lines(&["unknown"])), Ok(Sat::Unknown));
        assert_eq!(answer(&lines(&["timeout"])), Ok(Sat::Unknown));
        assert!(answer(&lines(&[])).unwrap_err().0.contains("(nothing)"));
        assert!(answer(&lines(&["unsat", "sat"]))
            .unwrap_err()
            .0
            .contains("2 lines"));
        assert!(answer(&lines(&["success"])).is_err());
    }

    /// A solver that prints the lines it is given for every batch.
    struct Prints(Vec<String>);

    impl Solver for Prints {
        fn exec(&mut self, _: &str) -> Result<Vec<String>, SolverError> {
            Ok(self.0.clone())
        }
    }

    /// `Solver::run` takes no line, and `Solver::check_sat` one, from a batch.
    #[test]
    fn a_batch_that_asks_nothing_prints_nothing() {
        assert_eq!(Prints(vec![]).run("(push)"), Ok(()));
        let e = Prints(vec!["unsat".into()]).run("(push)").unwrap_err();
        assert!(e.0.contains("ask for none: unsat"), "{e}");
        assert_eq!(Prints(vec!["unsat".into()]).check_sat(1), Ok(Sat::Unsat));
        assert!(Prints(vec!["unsat".into(), "sat".into()])
            .check_sat(1)
            .is_err());
    }

    #[test]
    fn parses_get_value_output() {
        let s = Sexp::parse("(((v0 p0) 2) ((v1 p0) E0!val!1) (now (- 3)))").unwrap();
        let Sexp::List(pairs) = s else { panic!() };
        assert_eq!(pairs.len(), 3);
        let Sexp::List(last) = &pairs[2] else {
            panic!()
        };
        assert_eq!(last[1].int(), Some(-3));
        assert_eq!(Sexp::parse("(a"), None);
    }
}
