//! The stack every thread of the tool runs on.

/// The stack, in bytes, of every thread that works on a model: the CLI's and the language
/// server's own (`rdra_ish_cli::main`, `rdra_ish_lsp::run_stdio`), the language server's
/// runtime, and the workers of exploration, `verify` and the proof. A walk over an expression
/// recurses once per level, up to the parser's `MAX_EXPR_DEPTH`, and the stack the OS gives a
/// process's first thread differs: 1 MiB on Windows, 8 MiB on Linux and macOS. The size is
/// reserved address space; a page takes memory only once the thread reaches it.
///
/// A debug build of `check` or `verify` takes about 1.1 MiB on a chain at the limit (claim S2
/// of docs/theory/syntax.md); `cli/tests/check_cli.rs` checks that a sixteenth of this size
/// holds it. The threads that only read a child's output line by line (TLC's and the batch
/// runner's readers) walk no expression and keep Rust's default.
pub const STACK_SIZE: usize = 64 << 20;

/// A thread builder with [`STACK_SIZE`].
pub fn thread() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(STACK_SIZE)
}

/// `scope.spawn(f)` on a thread of [`STACK_SIZE`]. Like `Scope::spawn`, it panics if the OS
/// cannot start the thread.
pub fn spawn_scoped<'scope, 'env, T: Send + 'scope>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    f: impl FnOnce() -> T + Send + 'scope,
) -> std::thread::ScopedJoinHandle<'scope, T> {
    thread()
        .spawn_scoped(scope, f)
        .expect("failed to spawn thread")
}
