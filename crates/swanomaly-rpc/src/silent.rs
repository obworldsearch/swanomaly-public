//! Closing silent (mute) connections of the servers, so that they give their socket, task and buffers back.
//!
//! The rules, applied to the bytes of each accepted TCP connection:
//! - no request reaches the application within [`Deadlines::first_request`] of the accept: closed. A client that says nothing, or that sends
//!   its headers or its HTTP/2 preface drop by drop, gets no further;
//! - after a first request, nothing is received for [`Deadlines::silence`]: closed. A live long stream is not silent: the server pings it
//!   (HTTP/2 keep-alive for gRPC, `Ping` frames for WebSocket) and the client answers;
//! - the client takes nothing of what is written for [`Deadlines::write_stall`]: closed.
//!
//! No limit of requests, sizes or connections is changed by this module.

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use axum::serve::{Listener, ListenerExt};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, Sleep};
use tonic::transport::server::{Connected, TcpConnectInfo};

/// The deadlines (policy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deadlines {
    /// From the accept to the first request.
    pub first_request: Duration,
    /// Without a byte received, once a first request was served. Above the 2 minutes of idle of the reverse proxy, which closes first.
    pub silence: Duration,
    /// Without the client taking a byte of a pending write.
    pub write_stall: Duration,
    /// How often the server pings an HTTP/2 connection or a WebSocket. Well under [`Deadlines::silence`].
    pub ping_every: Duration,
    /// How long an HTTP/2 ping may stay unanswered.
    pub ping_timeout: Duration,
}

impl Default for Deadlines {
    fn default() -> Deadlines {
        Deadlines {
            first_request: Duration::from_secs(10),
            silence: Duration::from_secs(180),
            write_stall: Duration::from_secs(60),
            ping_every: Duration::from_secs(30),
            ping_timeout: Duration::from_secs(20),
        }
    }
}

/// The open connections of one server: for each, whether a request has reached the application.
#[derive(Debug, Clone, Default)]
pub struct Guard {
    deadlines: Deadlines,
    open: Arc<Mutex<BTreeMap<SocketAddr, Arc<AtomicBool>>>>,
}

impl Guard {
    /// A guard with the given deadlines.
    #[must_use]
    pub fn new(deadlines: Deadlines) -> Guard {
        Guard { deadlines, open: Arc::default() }
    }

    /// The deadlines of this guard.
    #[must_use]
    pub fn deadlines(&self) -> Deadlines {
        self.deadlines
    }

    /// Connections held now.
    #[must_use]
    pub fn open(&self) -> usize {
        self.open.lock().map_or(0, |m| m.len())
    }

    /// Puts an accepted connection under the deadlines.
    #[must_use]
    pub fn wrap(&self, io: TcpStream) -> Guarded {
        let peer = io.peer_addr().ok();
        let served = Arc::new(AtomicBool::new(false));
        if let (Some(peer), Ok(mut open)) = (peer, self.open.lock()) {
            open.insert(peer, Arc::clone(&served));
        }
        let now = Instant::now();
        Guarded {
            io,
            guard: self.clone(),
            peer,
            served,
            accepted: now,
            last_byte: now,
            read_timer: Box::pin(tokio::time::sleep(self.deadlines.first_request)),
            write_timer: None,
        }
    }

    /// The layer that records that a connection has sent a request. The routes of a guarded server must go through it.
    pub fn track(&self, router: Router) -> Router {
        router.layer(axum::middleware::from_fn_with_state(self.clone(), mark_served))
    }

    /// Serves `router` over HTTP on `listener` under the deadlines; handlers keep `ConnectInfo<SocketAddr>`.
    ///
    /// # Errors
    /// The error of the server.
    pub async fn serve_http(&self, listener: TcpListener, router: Router) -> io::Result<()> {
        let listener = GuardedListener { inner: listener, guard: self.clone() }.tap_io(|_| {});
        axum::serve(listener, self.track(router).into_make_service_with_connect_info::<SocketAddr>()).await
    }

    fn served(&self, peer: SocketAddr) {
        if let Ok(open) = self.open.lock()
            && let Some(flag) = open.get(&peer)
        {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

async fn mark_served(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    let extensions = request.extensions();
    let peer = extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
        .or_else(|| extensions.get::<TcpConnectInfo>().and_then(|c| c.remote_addr));
    if let Some(peer) = peer {
        guard.served(peer);
    }
    next.run(request).await
}

/// An HTTP listener whose connections are under the deadlines.
struct GuardedListener {
    inner: TcpListener,
    guard: Guard,
}

impl Listener for GuardedListener {
    type Io = Guarded;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Guarded, SocketAddr) {
        // The accept of `axum` for a `TcpListener` logs and retries its errors.
        let (io, peer) = Listener::accept(&mut self.inner).await;
        (self.guard.wrap(io), peer)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }
}

/// A TCP connection that fails its reads or writes past a deadline, which makes the server drop it.
#[derive(Debug)]
pub struct Guarded {
    io: TcpStream,
    guard: Guard,
    peer: Option<SocketAddr>,
    served: Arc<AtomicBool>,
    accepted: Instant,
    last_byte: Instant,
    read_timer: Pin<Box<Sleep>>,
    write_timer: Option<Pin<Box<Sleep>>>,
}

fn silent(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, what)
}

impl Guarded {
    fn read_deadline(&self) -> Instant {
        let (from, wait) = if self.served.load(Ordering::Relaxed) {
            (self.last_byte, self.guard.deadlines.silence)
        } else {
            (self.accepted, self.guard.deadlines.first_request)
        };
        from.checked_add(wait).unwrap_or(from)
    }

    /// The result of a write, a flush or a shutdown: a pending one starts the stall deadline, any other clears it.
    fn stall<T>(&mut self, cx: &mut Context<'_>, result: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if result.is_ready() {
            self.write_timer = None;
            return result;
        }
        let wait = self.guard.deadlines.write_stall;
        let timer = self.write_timer.get_or_insert_with(|| Box::pin(tokio::time::sleep(wait)));
        match timer.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Err(silent("the client reads nothing"))),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl AsyncRead for Guarded {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        // Before reading: bytes sent drop by drop must not push the first-request deadline away.
        if !self.served.load(Ordering::Relaxed) && Instant::now() >= self.read_deadline() {
            return Poll::Ready(Err(silent("no request in time")));
        }
        let before = buf.filled().len();
        if let Poll::Ready(result) = Pin::new(&mut self.io).poll_read(cx, buf) {
            if buf.filled().len() > before {
                self.last_byte = Instant::now();
            }
            return Poll::Ready(result);
        }
        loop {
            let deadline = self.read_deadline();
            if self.read_timer.deadline() != deadline {
                self.read_timer.as_mut().reset(deadline);
            }
            if self.read_timer.as_mut().poll(cx).is_pending() {
                return Poll::Pending;
            }
            // The timer may be the one of before the first request: the deadline in force now decides.
            if self.read_deadline() <= Instant::now() {
                return Poll::Ready(Err(silent("silent connection")));
            }
        }
    }
}

impl AsyncWrite for Guarded {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.io).poll_write(cx, buf);
        self.stall(cx, result)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.io).poll_write_vectored(cx, bufs);
        self.stall(cx, result)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.io).poll_flush(cx);
        self.stall(cx, result)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.io).poll_shutdown(cx);
        self.stall(cx, result)
    }
}

impl Connected for Guarded {
    type ConnectInfo = TcpConnectInfo;

    fn connect_info(&self) -> TcpConnectInfo {
        self.io.connect_info()
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        if let Some(peer) = self.peer
            && let Ok(mut open) = self.guard.open.lock()
            && open.get(&peer).is_some_and(|flag| Arc::ptr_eq(flag, &self.served))
        {
            open.remove(&peer);
        }
    }
}

#[cfg(test)]
#[path = "silent_tests.rs"]
mod tests;
