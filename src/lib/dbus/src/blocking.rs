//! A connection for code without async: Matte's services are threads that
//! make a call and wait for its reply. zbus 6 has only the async API; each
//! function here runs it to its end on the calling thread.
//!
//! zbus reads the connection and answers the calls to its objects on the
//! thread inside one of these functions, or on a thread of its own while
//! none is. So a method of a served object must not use this module: it
//! would wait for the thread it is on (zbus panics). Such a method is
//! `async` and takes the `zbus::Connection` it was called on
//! (`#[zbus(connection)]`).

use futures_core::Stream;
use std::num::NonZeroUsize;
use std::pin::Pin;
use zbus::message::Message;
use zbus::names::{BusName, InterfaceName, MemberName};
use zbus::object_server::Interface;
use zbus::{block_on, MatchRule, MessageStream, ObjectPath};

/// A connection to a bus. Clones are the same connection.
#[derive(Clone, Debug)]
pub struct Connection(zbus::Connection);

impl Connection {
    /// Connect to the system bus.
    pub fn system() -> zbus::Result<Self> {
        block_on(zbus::Connection::system()).map(Self)
    }

    /// The async connection.
    pub fn inner(&self) -> &zbus::Connection {
        &self.0
    }

    /// Our own name on the bus (":1.42").
    pub fn unique_name(&self) -> Option<&str> {
        self.0.unique_name().map(|n| n.as_str())
    }

    /// Call a method and wait for its reply.
    pub fn call_method<'d, 'p, 'i, 'm, D, P, I, M, B>(
        &self,
        destination: Option<D>,
        path: P,
        interface: Option<I>,
        method: M,
        body: &B,
    ) -> zbus::Result<Message>
    where
        D: TryInto<BusName<'d>>,
        P: TryInto<ObjectPath<'p>>,
        I: TryInto<InterfaceName<'i>>,
        M: TryInto<MemberName<'m>>,
        D::Error: Into<zbus::Error>,
        P::Error: Into<zbus::Error>,
        I::Error: Into<zbus::Error>,
        M::Error: Into<zbus::Error>,
        B: serde::Serialize + zbus::wire::DynamicType,
    {
        block_on(
            self.0
                .call_method(destination, path, interface, method, body),
        )
    }

    /// Serve `object` at `path`.
    pub fn serve(&self, path: &str, object: impl Interface) -> zbus::Result<()> {
        block_on(self.0.object_server().at(path, object)).map(|_| ())
    }

    /// The messages that match `rule` from now on, `queued` at most waiting
    /// to be read.
    pub fn messages(&self, rule: MatchRule<'_>, queued: usize) -> zbus::Result<Messages> {
        block_on(MessageStream::for_match_rule(
            rule,
            &self.0,
            NonZeroUsize::new(queued),
        ))
        .map(Messages)
    }
}

/// Messages as they come; ends with the connection.
pub struct Messages(MessageStream);

impl Iterator for Messages {
    type Item = zbus::Result<Message>;

    fn next(&mut self) -> Option<Self::Item> {
        block_on(std::future::poll_fn(|cx| {
            Pin::new(&mut self.0).poll_next(cx)
        }))
    }
}
