//! The PostgreSQL server the tests of the generated stores run on. They read its URL from
//! `TEST_DATABASE_URL`, deep in a test binary, so what is missing shows up there minutes after the
//! command started, as a panic. `check --code=run` looks first, and starts a server of its own
//! where the table names one (`test_database`).

use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use rdra_ish_core::project::{CodeTarget, Manifest, StoreDialect};

use super::CodeDiagnostic;

/// Where the generated `db` finds the server.
pub(super) const URL: &str = "TEST_DATABASE_URL";

/// How long a server takes to answer, the pull of its image left out.
const START: Duration = Duration::from_secs(60);

/// A server lives at most this long, where even [`Container::guard`] did not end it.
const LIFETIME_SECONDS: &str = "3600";

/// What the run of a table has for its tests.
#[derive(Debug)]
pub(super) enum TestDatabase {
    /// The environment as it is: a server is named and answers, or the tests need none.
    AsIs,
    /// A server of this image, for the run to start.
    Image(String),
    /// No server.
    Missing(CodeDiagnostic),
}

impl TestDatabase {
    /// The server of the table `name`: the one of the environment, else the one it asks for.
    pub fn of(name: &str, target: &CodeTarget, manifest: &Manifest) -> Result<TestDatabase> {
        if !reads_the_url(name, target, manifest) {
            return Ok(TestDatabase::AsIs);
        }
        let own_command = target.run.is_some();
        let table = format!("[code.{name}]");
        let given = std::env::var(URL).unwrap_or_default();
        if !given.is_empty() {
            let named = host_of(&given).filter(|_| !own_command);
            return Ok(match named.filter(|host| !answers(host)) {
                None => TestDatabase::AsIs,
                Some(host) => TestDatabase::Missing(missing(
                    format!("{table}: nothing answers at {host}, the server {URL} names"),
                    "start it, or unset the variable and name an image as `test_database`"
                        .to_string(),
                )),
            });
        }
        match &target.test_database {
            Some(image) => Ok(TestDatabase::Image(image.clone())),
            // It may start a server, or name one, itself.
            None if own_command => Ok(TestDatabase::AsIs),
            None => Ok(TestDatabase::Missing(missing(
                format!("{table}: the tests need a PostgreSQL server, and {URL} is not set"),
                format!(
                    "add `test_database = \"postgres:17\"` to {table}, and each run starts one in Docker and removes it; or set {URL} to a server of yours, where they make temporary tables only"
                ),
            ))),
        }
    }
}

/// Whether the table's own `run` command is all that can know a server: the tests that the default
/// commands run would find none.
pub(super) fn left_to_run(name: &str, target: &CodeTarget, manifest: &Manifest) -> bool {
    target.run.is_some()
        && target.test_database.is_none()
        && std::env::var_os(URL).is_none_or(|url| url.is_empty())
        && reads_the_url(name, target, manifest)
}

/// Whether the tests of the table read [`URL`]: its stores are over PostgreSQL, and its `db`,
/// which is the user's to edit, still names the variable.
fn reads_the_url(name: &str, target: &CodeTarget, manifest: &Manifest) -> bool {
    let (Some(StoreDialect::Postgres), Some(dir)) = (target.database(), &target.skeletons) else {
        return false;
    };
    let ext = if name == "rust" { "rs" } else { name };
    let db = manifest.dir().join(dir).join(format!("db.{ext}"));
    std::fs::read_to_string(db).is_ok_and(|text| text.contains(URL))
}

fn missing(message: String, fix: String) -> CodeDiagnostic {
    CodeDiagnostic {
        name: "CodeTestDatabase".to_string(),
        message,
        model: None,
        code: None,
        fix: Some(fix),
        warning: false,
    }
}

/// `host:port` of a PostgreSQL URL, without its user and password. `None` for one that names no
/// host this reads, such as a socket: the driver knows more of them.
fn host_of(url: &str) -> Option<String> {
    let rest = (url.strip_prefix("postgres://")).or_else(|| url.strip_prefix("postgresql://"))?;
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?;
    if host.is_empty() || host.contains([',', '%']) || rest[end..].contains("host=") {
        return None;
    }
    let ported = (host.rsplit_once(':'))
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()));
    Some(match ported {
        true => host.to_string(),
        false => format!("{host}:5432"),
    })
}

fn answers(host: &str) -> bool {
    let Ok(mut all) = host.to_socket_addrs() else {
        return false;
    };
    all.any(|at| TcpStream::connect_timeout(&at, Duration::from_secs(2)).is_ok())
}

/// A server in Docker, removed with the value.
#[derive(Debug)]
pub(super) struct Container {
    id: String,
    url: String,
    guard: Option<Child>,
}

impl Container {
    /// The server of the table `name`, or the finding that says why there is none.
    pub fn of(name: &str, image: &str) -> Result<Container, Box<CodeDiagnostic>> {
        Container::start(image).map_err(|why| {
            Box::new(missing(
                format!("[code.{name}]: `test_database` started no server: {why:#}"),
                format!("start Docker, or set {URL} to a PostgreSQL server"),
            ))
        })
    }

    /// The variable the commands of the run get.
    pub fn env(&self) -> Vec<(String, String)> {
        vec![(URL.to_string(), self.url.clone())]
    }

    fn start(image: &str) -> Result<Container> {
        if image.is_empty() || image.starts_with('-') {
            bail!("`{image}` is no image");
        }
        eprintln!("starting {image} in Docker for the tests");
        // Nothing of it is kept, so it need not wait for the disk.
        let id = docker(&[
            "run",
            "--detach",
            "--rm",
            "--label=rdra-ish=test-database",
            "--env=POSTGRES_HOST_AUTH_METHOD=trust",
            "--publish=127.0.0.1::5432",
            image,
            "timeout",
            LIFETIME_SECONDS,
            "docker-entrypoint.sh",
            "postgres",
            "-c",
            "fsync=off",
            "-c",
            "synchronous_commit=off",
        ])?;
        // From here on a failure removes it.
        let mut started = Container {
            guard: Container::guard(&id),
            id,
            url: String::new(),
        };
        let ports = docker(&["port", &started.id, "5432/tcp"])?;
        let at = ports.lines().next().unwrap_or_default().trim();
        let since = Instant::now();
        // The image first runs a server on its socket alone, to set the database up.
        while docker(&["exec", &started.id, "pg_isready", "-h", "127.0.0.1", "-q"]).is_err() {
            if since.elapsed() > START {
                bail!("{image} did not answer within {} s", START.as_secs());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        started.url = format!("postgres://postgres@{at}/postgres");
        Ok(started)
    }
}

impl Container {
    /// A process in the container that ends it when this one is gone, by Ctrl-C or a kill, where no `drop`
    /// runs: its input ends then.
    fn guard(id: &str) -> Option<Child> {
        let mut guard = Command::new("docker");
        guard.args(["exec", "--interactive", "--user=root", id, "sh", "-c"]);
        guard.arg("cat >/dev/null; kill -INT 1");
        guard.stdin(Stdio::piped()).stdout(Stdio::null());
        guard.stderr(Stdio::null()).spawn().ok()
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        let _ = docker(&["rm", "--force", "--volumes", &self.id]);
        if let Some(guard) = &mut self.guard {
            let _ = guard.kill();
            let _ = guard.wait();
        }
    }
}

/// What `docker` prints, or why it failed.
fn docker(args: &[&str]) -> Result<String> {
    let out = Command::new("docker")
        .args(args)
        .output()
        .context("cannot run `docker`")?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        let last = why.lines().rev().find(|l| !l.trim().is_empty());
        bail!(
            "`docker {}`: {}",
            args[0],
            last.unwrap_or("it failed").trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::host_of;

    #[test]
    fn the_host_of_a_url_leaves_out_who_connects() {
        for (url, host) in [
            ("postgres://u:p@db.test:55432/x", Some("db.test:55432")),
            (
                "postgresql://db.test/x?sslmode=disable",
                Some("db.test:5432"),
            ),
            ("postgres://u:p%40@[::1]:5433/x", Some("[::1]:5433")),
            ("postgres://[::1]/x", Some("[::1]:5432")),
            // A socket, several servers, and a text of another form are the driver's to read.
            ("postgres:///x?host=/tmp", None),
            ("postgres://u@%2Ftmp/x", None),
            ("postgres://a:1,b:2/x", None),
            ("host=localhost user=u", None),
        ] {
            assert_eq!(host_of(url).as_deref(), host, "{url}");
        }
    }
}
