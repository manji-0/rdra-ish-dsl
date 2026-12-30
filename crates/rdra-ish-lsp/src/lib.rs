//! RDRA-ish Language Server.

pub mod backend;
pub mod catch_panic;
pub mod code_actions;
pub mod code_fingerprints;
pub mod code_lens;
pub mod completion;
pub mod convert;
pub mod document;
pub mod exit;
pub mod folding;
pub mod hover;
pub mod inlay_hints;
pub mod lifecycle;
pub mod linked_editing;
pub mod predicates;
pub mod refs;
pub mod rename;
pub mod semantic_tokens;
pub mod symbols;
pub mod uri;

#[cfg(test)]
mod workspace_test;

pub use backend::Backend;
use rdra_ish_core::stack::STACK_SIZE;

/// Serves the language server over stdin and stdout until the client exits. Both
/// `rdra-ish-lsp` and `rdra-ish lsp` run this; stdout carries only the protocol.
///
/// Every thread of the server has [`STACK_SIZE`]: the one that drives the protocol, where the
/// requests are answered, and the runtime's workers and blocking threads, where the analysis
/// and the background check run. A request walks the model's expressions, which nest up to the
/// parser's depth limit, and the caller's stack can be 1 MiB (a Windows process's first thread).
/// A panic on the protocol's thread comes back to the caller.
///
/// Returns the exit code of the process ([`exit::Asked::code`]).
pub fn run_stdio() -> u8 {
    let server = rdra_ish_core::stack::thread()
        .name("main".into())
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_stack_size(STACK_SIZE)
                .build()
                .expect("start the tokio runtime");
            let asked = exit::Asked::default();
            runtime.block_on(async {
                let (service, socket) = tower_lsp::LspService::new(Backend::new);
                let stdin = exit::UntilExit(tokio::io::stdin(), asked.clone());
                tower_lsp::Server::new(stdin, tokio::io::stdout(), socket)
                    .serve(exit::Noted(catch_panic::CatchPanic(service), asked.clone()))
                    .await;
            });
            // A read of stdin the client has not closed never returns.
            runtime.shutdown_background();
            asked.code()
        })
        .expect("failed to spawn the language server's thread");
    match server.join() {
        Ok(code) => code,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
