//! Ends the server on the client's `exit`. tower-lsp reads on until stdin closes, so a client
//! that waits for the process before it closes the pipe would wait for ever.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, ReadBuf};
use tower_lsp::jsonrpc::{Request, Response};
use tower_service::Service;

/// What the client has asked for so far.
#[derive(Clone, Default)]
pub struct Asked(Arc<Flags>);

#[derive(Default)]
struct Flags {
    shutdown: AtomicBool,
    exit: AtomicBool,
}

impl Asked {
    /// The process's exit code, as the protocol has it: 1 on an `exit` with no `shutdown`
    /// before it.
    pub fn code(&self) -> u8 {
        let unannounced =
            self.0.exit.load(Ordering::Relaxed) && !self.0.shutdown.load(Ordering::Relaxed);
        u8::from(unannounced)
    }
}

/// Notes `shutdown` and `exit` on their way to the service.
pub struct Noted<S>(pub S, pub Asked);

impl<S: Service<Request, Response = Option<Response>>> Service<Request> for Noted<S> {
    type Response = Option<Response>;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), S::Error>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, request: Request) -> S::Future {
        match request.method() {
            "shutdown" => self.1 .0.shutdown.store(true, Ordering::Relaxed),
            "exit" => self.1 .0.exit.store(true, Ordering::Relaxed),
            _ => {}
        }
        self.0.call(request)
    }
}

/// The client's messages, which end after `exit`. The server calls the service with a message
/// before it reads the next one, so no read is waiting when the flag goes up.
pub struct UntilExit<R>(pub R, pub Asked);

impl<R: AsyncRead + Unpin> AsyncRead for UntilExit<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.1 .0.exit.load(Ordering::Relaxed) {
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}
