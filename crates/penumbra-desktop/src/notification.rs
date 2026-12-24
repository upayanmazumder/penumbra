//! Notification app names from a D-Bus monitor.

use futures_util::StreamExt;
use zbus::message::Type;
use zbus::{Connection, Message, MessageStream, Variant};

use crate::DesktopError;

const RULE: &str = "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";
const INTERFACE: &str = "org.freedesktop.Notifications";
const MEMBER: &str = "Notify";

/// The body of `org.freedesktop.Notifications.Notify`.
type NotifyBody<'a> = (
    &'a str,
    u32,
    &'a str,
    &'a str,
    &'a str,
    Vec<&'a str>,
    std::collections::HashMap<&'a str, Variant<'a>>,
    i32,
);

/// Watches `org.freedesktop.Notifications.Notify` calls on the bus.
///
/// It turns its own connection into a monitor with `BecomeMonitor`. A monitor connection cannot
/// send messages, so the watcher owns it and nothing else uses it.
pub struct NotificationWatcher {
    // The stream closes when the connection drops, so the watcher keeps it.
    _connection: Connection,
    messages: MessageStream,
}

impl std::fmt::Debug for NotificationWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationWatcher")
            .finish_non_exhaustive()
    }
}

impl NotificationWatcher {
    /// Opens a new session bus connection and makes it a monitor.
    pub async fn new() -> Result<Self, DesktopError> {
        Self::with_connection(Connection::session().await?).await
    }

    /// Makes the given connection a monitor. Pass a connection that nothing else uses.
    pub async fn with_connection(connection: Connection) -> Result<Self, DesktopError> {
        // Subscribe first so that no call after the reply is lost.
        let messages = MessageStream::from(&connection);
        connection
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus.Monitoring"),
                "BecomeMonitor",
                &(&[RULE] as &[&str], 0u32),
            )
            .await?;
        Ok(Self {
            _connection: connection,
            messages,
        })
    }

    /// Waits for the next notification and returns its `app_name`.
    ///
    /// The app name can be empty. It returns `None` when the connection closes.
    pub async fn next(&mut self) -> Option<String> {
        while let Some(message) = self.messages.next().await {
            if let Some(app_name) = message.ok().as_ref().and_then(app_name) {
                return Some(app_name);
            }
        }
        None
    }
}

/// Returns argument 0 of a `Notify` call. Other messages give `None`.
fn app_name(message: &Message) -> Option<String> {
    if message.message_type() != Type::MethodCall {
        return None;
    }
    let header = message.header();
    if header.interface()?.as_str() != INTERFACE || header.member()?.as_str() != MEMBER {
        return None;
    }
    let body = message.body();
    let (app_name, ..): NotifyBody<'_> = body.deserialize().ok()?;
    Some(app_name.to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::{Message, Variant};

    use super::app_name;

    fn notify(interface: &str, member: &str) -> Message {
        let hints: HashMap<&str, Variant<'_>> = HashMap::new();
        Message::method_call("/org/freedesktop/Notifications", member)
            .interface(interface)
            .build(&(
                "mpv",
                0u32,
                "",
                "Title",
                "Body",
                Vec::<&str>::new(),
                hints,
                -1i32,
            ))
            .unwrap()
    }

    #[test]
    fn reads_the_app_name_of_notify() {
        let message = notify("org.freedesktop.Notifications", "Notify");
        assert_eq!(app_name(&message).as_deref(), Some("mpv"));
    }

    #[test]
    fn ignores_other_members_and_interfaces() {
        assert_eq!(
            app_name(&notify(
                "org.freedesktop.Notifications",
                "CloseNotification"
            )),
            None
        );
        assert_eq!(app_name(&notify("org.example.Other", "Notify")), None);
    }

    #[test]
    fn ignores_a_body_of_the_wrong_type() {
        let message = Message::method_call("/org/freedesktop/Notifications", "Notify")
            .interface("org.freedesktop.Notifications")
            .build(&("only a string",))
            .unwrap();
        assert_eq!(app_name(&message), None);
    }
}
