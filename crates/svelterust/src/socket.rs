//! WebSockets as remote functions: a `socket` module in a `*.remote.rs` file holds functions that
//! take a [`Socket`] and talk to the browser for as long as the connection lasts.
//!
//! ```ignore
//! // src/routes/chat/room.remote.rs
//! use svelterust::prelude::*;
//!
//! pub mod socket {
//!     use super::*;
//!
//!     pub async fn chat(mut socket: Socket<Said, Heard>, Arg(room): Arg<String>, State(hub): State<Hub>) -> Result<()> {
//!         let mut heard = hub.join(&room);
//!         loop {
//!             tokio::select! {
//!                 said = socket.recv() => match said {
//!                     Some(said) => hub.say(&room, said?),
//!                     None => return Ok(()),
//!                 },
//!                 Ok(msg) = heard.recv() => socket.send(msg).await?,
//!             }
//!         }
//!     }
//! }
//! ```
//!
//! ```svelte
//! <script lang="ts">
//!   import { chat } from './room.remote';
//!   const room = chat.connect('lobby');
//! </script>
//! <p>{room.current?.text}</p>
//! <button onclick={() => room.send({ text: 'hi' })}>Say hi</button>
//! ```
//!
//! # Closing
//!
//! The socket closes when the function returns. After `Ok` or an expected [`error`](crate::error()),
//! the browser stays disconnected. After any other error, or when the connection is lost, the
//! browser reconnects.
//!
//! # Limits
//!
//! A message from the browser can be at most 1 MiB. When 64 outgoing messages are waiting,
//! [`SocketSender::send`] waits for the browser.

use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures::SinkExt;
use futures::future::BoxFuture;
use futures::stream::{SplitStream, StreamExt};
use http::request::Parts;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::{mpsc, oneshot};

use crate::codegen::{TsType, TypeCollector, ts_type};
use crate::error::{Error, error};
use crate::remote::{Arg, NoArg, WithArg};

/// Keeps idle connections open through proxies and NAT.
const PING_INTERVAL: Duration = Duration::from_secs(20);

const SEND_BUFFER: usize = 64;

const MAX_MESSAGE_SIZE: usize = 1 << 20;

const CLOSE_NORMAL: u16 = 1000;

const CLOSE_INTERNAL_ERROR: u16 = 1011;

const CLOSE_GOING_AWAY: u16 = 1001;

/// Close codes from this offset carry an HTTP status: 4403 for `error(403, ..)`.
const CLOSE_HTTP_BASE: u16 = 4000;

/// RFC 6455 limits a close frame to 125 bytes, and the code uses 2 of them.
const MAX_CLOSE_REASON: usize = 123;

/// A message type that a [`Socket`] sends or receives. Types with serde and `ts_rs` derives are
/// sent as JSON text. [`Binary`] is sent as a binary frame.
pub trait SocketMessage: Sized + Send + 'static {
    #[doc(hidden)]
    fn encode(self) -> Result<Message, Error>;
    #[doc(hidden)]
    fn decode(message: Message) -> Result<Self, Error>;
    #[doc(hidden)]
    fn ts_type(collector: &mut TypeCollector) -> TsType;
}

impl<T> SocketMessage for T
where
    T: Serialize + DeserializeOwned + ts_rs::TS + Send + 'static,
{
    fn encode(self) -> Result<Message, Error> {
        let text = serde_json::to_string(&self).map_err(Error::unexpected)?;
        Ok(Message::Text(text.into()))
    }

    fn decode(message: Message) -> Result<Self, Error> {
        match message {
            Message::Text(text) => serde_json::from_str(text.as_str())
                .map_err(|e| error(400, format!("Invalid message: {e}"))),
            _ => Err(error(400, "Expected a JSON text message")),
        }
    }

    fn ts_type(collector: &mut TypeCollector) -> TsType {
        ts_type::<T>(collector)
    }
}

/// A raw binary message: a `Uint8Array` in the browser.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Binary(pub Bytes);

impl SocketMessage for Binary {
    fn encode(self) -> Result<Message, Error> {
        Ok(Message::Binary(self.0))
    }

    fn decode(message: Message) -> Result<Self, Error> {
        match message {
            Message::Binary(bytes) => Ok(Binary(bytes)),
            _ => Err(error(400, "Expected a binary message")),
        }
    }

    fn ts_type(_: &mut TypeCollector) -> TsType {
        "Uint8Array".into()
    }
}

/// The connection a `socket` remote function talks over: it receives `In` from the browser and
/// sends `Out` to it. The socket closes when the function returns.
pub struct Socket<In, Out> {
    incoming: SplitStream<WebSocket>,
    sender: SocketSender<Out>,
    _in: PhantomData<fn() -> In>,
}

/// The sending half of a [`Socket`]. Clone it to send from other tasks.
pub struct SocketSender<Out> {
    tx: mpsc::Sender<Message>,
    _out: PhantomData<fn(Out)>,
}

impl<Out> Clone for SocketSender<Out> {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            _out: PhantomData,
        }
    }
}

/// The receiving half of a [`Socket`].
pub struct SocketReceiver<In> {
    incoming: SplitStream<WebSocket>,
    _in: PhantomData<fn() -> In>,
}

/// The browser closed the connection, so the message was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the socket is closed")
    }
}

impl std::error::Error for Closed {}

impl<In: SocketMessage, Out: SocketMessage> Socket<In, Out> {
    /// The next message from the browser, or `None` once it has closed the connection. A message
    /// that does not decode as `In` is an `Err`, and the socket stays open.
    pub async fn recv(&mut self) -> Option<Result<In, Error>> {
        next_message(&mut self.incoming).await
    }

    /// Sends a message, waiting while too many earlier ones are still on their way.
    pub async fn send(&self, message: Out) -> Result<(), Closed> {
        self.sender.send(message).await
    }

    /// A handle that sends on this socket from anywhere.
    pub fn sender(&self) -> SocketSender<Out> {
        self.sender.clone()
    }

    /// Splits the socket so one task can receive while others send.
    pub fn split(self) -> (SocketSender<Out>, SocketReceiver<In>) {
        (
            self.sender,
            SocketReceiver {
                incoming: self.incoming,
                _in: PhantomData,
            },
        )
    }
}

impl<Out: SocketMessage> SocketSender<Out> {
    /// Sends a message, waiting while too many earlier ones are still on their way.
    pub async fn send(&self, message: Out) -> Result<(), Closed> {
        let message = message.encode().map_err(|e| {
            tracing::error!("socket message did not encode: {e}");
            Closed
        })?;
        self.tx.send(message).await.map_err(|_| Closed)
    }

    /// Whether the connection has closed.
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

impl<In: SocketMessage> SocketReceiver<In> {
    /// The next message from the browser, or `None` once it has closed the connection. A message
    /// that does not decode as `In` is an `Err`, and the socket stays open.
    pub async fn recv(&mut self) -> Option<Result<In, Error>> {
        next_message(&mut self.incoming).await
    }
}

async fn next_message<In: SocketMessage>(
    incoming: &mut SplitStream<WebSocket>,
) -> Option<Result<In, Error>> {
    loop {
        match incoming.next().await? {
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
            Ok(message) => return Some(In::decode(message)),
        }
    }
}

/// What a socket function returns: `Result<(), E>` or `()`.
pub trait SocketOutput: Send + 'static {
    fn into_result(self) -> Result<(), Error>;
}

impl SocketOutput for () {
    fn into_result(self) -> Result<(), Error> {
        Ok(())
    }
}

impl<E: Into<Error> + Send + 'static> SocketOutput for Result<(), E> {
    fn into_result(self) -> Result<(), Error> {
        self.map_err(Into::into)
    }
}

#[doc(hidden)]
pub type Prepared<In, Out> =
    Box<dyn FnOnce(Socket<In, Out>) -> BoxFuture<'static, Result<(), Error>> + Send>;

#[doc(hidden)]
pub type Preparing<In, Out> = BoxFuture<'static, Result<Prepared<In, Out>, Error>>;

/// A `socket` remote function: it takes a [`Socket`], then optionally an [`Arg`], then any
/// extractors.
pub trait SocketRemote<Args>: Clone + Send + Sync + 'static {
    type Arg: DeserializeOwned + ts_rs::TS + 'static;
    type In: SocketMessage;
    type Out: SocketMessage;
    const TAKES_ARG: bool;
    /// The extractors can still reject the request with an HTTP error.
    #[doc(hidden)]
    fn prepare(self, parts: Parts) -> Preparing<Self::In, Self::Out>;
}

macro_rules! impl_socket {
    ($($ty:ident),*) => {
        #[allow(non_snake_case, unused_mut, unused_variables)]
        impl<F, Fut, R, I, O, A, $($ty,)*> SocketRemote<(WithArg, I, O, A, $($ty,)*)> for F
        where
            F: FnOnce(Socket<I, O>, Arg<A>, $($ty),*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: SocketOutput,
            I: SocketMessage,
            O: SocketMessage,
            A: DeserializeOwned + ts_rs::TS + Send + 'static,
            $($ty: FromRequestParts<()> + Send + 'static,)*
        {
            type Arg = A;
            type In = I;
            type Out = O;
            const TAKES_ARG: bool = true;

            fn prepare(self, parts: Parts) -> Preparing<I, O> {
                Box::pin(async move {
                    let mut parts = parts;
                    let arg = crate::remote::take_arg::<A>(&parts)?;
                    $(
                        let $ty = $ty::from_request_parts(&mut parts, &()).await.map_err(crate::remote::rejection)?;
                    )*
                    let run: Prepared<I, O> =
                        Box::new(move |socket| Box::pin(async move { (self)(socket, Arg(arg), $($ty),*).await.into_result() }));
                    Ok(run)
                })
            }
        }

        #[allow(non_snake_case, unused_mut, unused_variables)]
        impl<F, Fut, R, I, O, $($ty,)*> SocketRemote<(NoArg, I, O, $($ty,)*)> for F
        where
            F: FnOnce(Socket<I, O>, $($ty),*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: SocketOutput,
            I: SocketMessage,
            O: SocketMessage,
            $($ty: FromRequestParts<()> + Send + 'static,)*
        {
            type Arg = ();
            type In = I;
            type Out = O;
            const TAKES_ARG: bool = false;

            fn prepare(self, parts: Parts) -> Preparing<I, O> {
                Box::pin(async move {
                    let mut parts = parts;
                    $(
                        let $ty = $ty::from_request_parts(&mut parts, &()).await.map_err(crate::remote::rejection)?;
                    )*
                    let run: Prepared<I, O> =
                        Box::new(move |socket| Box::pin(async move { (self)(socket, $($ty),*).await.into_result() }));
                    Ok(run)
                })
            }
        }
    };
}

impl_socket!();
impl_socket!(T1);
impl_socket!(T1, T2);
impl_socket!(T1, T2, T3);
impl_socket!(T1, T2, T3, T4);
impl_socket!(T1, T2, T3, T4, T5);
impl_socket!(T1, T2, T3, T4, T5, T6);
impl_socket!(T1, T2, T3, T4, T5, T6, T7);
impl_socket!(T1, T2, T3, T4, T5, T6, T7, T8);

type Upgrade = Arc<dyn Fn(Parts) -> BoxFuture<'static, Result<Response, Error>> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Stopped(futures::future::Shared<BoxFuture<'static, ()>>);

impl Stopped {
    pub(crate) fn new(stopped: impl Future<Output = ()> + Send + 'static) -> Self {
        Self(futures::FutureExt::shared(
            Box::pin(stopped) as BoxFuture<'static, ()>
        ))
    }
}

#[derive(Clone)]
pub(crate) struct ErasedSocket {
    pub(crate) upgrade: Upgrade,
    pub(crate) arg_type: Option<fn(&mut TypeCollector) -> TsType>,
    pub(crate) in_type: fn(&mut TypeCollector) -> TsType,
    pub(crate) out_type: fn(&mut TypeCollector) -> TsType,
}

impl ErasedSocket {
    pub(crate) fn new<F: SocketRemote<A>, A>(id: &'static str, f: F) -> Self {
        Self {
            upgrade: Arc::new(move |parts| {
                let f = f.clone();
                Box::pin(async move {
                    let mut parts = parts;
                    let ws = WebSocketUpgrade::from_request_parts(&mut parts, &())
                        .await
                        .map_err(crate::remote::rejection)?;
                    let stopped = parts.extensions.remove::<Stopped>();
                    let run = f.prepare(parts).await?;
                    Ok(ws
                        .max_message_size(MAX_MESSAGE_SIZE)
                        .on_upgrade(move |ws| serve(id, ws, run, stopped))
                        .into_response())
                })
            }),
            arg_type: F::TAKES_ARG.then_some(ts_type::<F::Arg> as fn(&mut TypeCollector) -> TsType),
            in_type: F::In::ts_type,
            out_type: F::Out::ts_type,
        }
    }
}

/// A writer task owns the sending half, so that several senders and the pings can share it.
async fn serve<In: SocketMessage, Out: SocketMessage>(
    id: &'static str,
    ws: WebSocket,
    run: Prepared<In, Out>,
    stopped: Option<Stopped>,
) {
    let (mut sink, incoming) = ws.split();
    let (tx, mut rx) = mpsc::channel::<Message>(SEND_BUFFER);
    let (close_tx, close_rx) = oneshot::channel::<CloseFrame>();
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(PING_INTERVAL);
        ping.tick().await;
        let mut close_rx = close_rx;
        let mut open = true;
        loop {
            tokio::select! {
                message = rx.recv(), if open => match message {
                    Some(message) => {
                        if sink.send(message).await.is_err() {
                            return;
                        }
                    }
                    None => open = false,
                },
                frame = &mut close_rx => {
                    while let Ok(message) = rx.try_recv() {
                        if sink.send(message).await.is_err() {
                            return;
                        }
                    }
                    let _ = sink.send(Message::Close(frame.ok())).await;
                    return;
                }
                _ = ping.tick() => {
                    if sink.send(Message::Ping(Bytes::new())).await.is_err() {
                        return;
                    }
                }
            }
        }
    });
    let socket = Socket {
        incoming,
        sender: SocketSender {
            tx: tx.clone(),
            _out: PhantomData,
        },
        _in: PhantomData,
    };
    let stopped = async {
        match stopped {
            Some(stopped) => stopped.0.await,
            None => std::future::pending().await,
        }
    };
    let result = tokio::select! {
        result = run(socket) => result,
        _ = stopped => {
            let _ = close_tx.send(close_frame(CLOSE_GOING_AWAY, "Server stopped"));
            let _ = writer.await;
            return;
        }
    };
    let browser_left = tx.is_closed();
    drop(tx);
    let frame = match result {
        Ok(()) => close_frame(CLOSE_NORMAL, ""),
        Err(e) if browser_left => {
            tracing::debug!(
                socket = id,
                "socket function ended after the browser left: {e}"
            );
            return;
        }
        Err(Error::Http { status, body }) => {
            let message = body
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or_default()
                .to_owned();
            close_frame(CLOSE_HTTP_BASE + status.as_u16(), &message)
        }
        Err(e) => {
            tracing::error!(socket = id, "socket function failed: {e}");
            close_frame(CLOSE_INTERNAL_ERROR, "Internal Error")
        }
    };
    let _ = close_tx.send(frame);
    let _ = writer.await;
}

fn close_frame(code: u16, reason: &str) -> CloseFrame {
    let mut end = reason.len().min(MAX_CLOSE_REASON);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    CloseFrame {
        code,
        reason: Utf8Bytes::from(&reason[..end]),
    }
}
