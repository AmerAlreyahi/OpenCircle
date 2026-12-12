//! Work off the UI thread: `background` (a thread whose messages arrive as a `Task`)
//! and the shortcut triggers' stream.

use std::sync::Mutex;

use iced::Task;
use iced::futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use iced::futures::stream::{self, Stream, StreamExt};

use crate::Trigger;

/// Handed from `run` to the subscription (a subscription builder can't capture).
static TRIGGERS: Mutex<Option<UnboundedReceiver<Trigger>>> = Mutex::new(None);

/// Hands `run`'s trigger receiver to the subscription.
pub(crate) fn set_triggers(rx: UnboundedReceiver<Trigger>) {
    *TRIGGERS.lock().unwrap() = Some(rx);
}

/// Runs `work` on its own thread; what it sends arrives as messages, so the UI
/// never waits on it. Dropping (aborting) the task disconnects `work`'s sender.
pub(crate) fn background<T: Send + 'static>(
    work: impl FnOnce(&UnboundedSender<T>) + Send + 'static,
) -> Task<T> {
    let (tx, rx) = mpsc::unbounded();
    // (tests: the test's name, so what it copies is its own, `copy::copied`)
    let name = match cfg!(test) {
        true => std::thread::current().name().unwrap_or_default().into(),
        false => "background".into(),
    };
    let spawned = std::thread::Builder::new()
        .name(name)
        .spawn(move || work(&tx));
    if let Err(e) = spawned {
        crate::log!("cannot start a thread: {e}");
    }
    Task::stream(rx)
}

/// The editor's drag-out file made on a worker (the picture flattened, its PNG or JPEG written),
/// answered as `annotate::Message::DragReady`: the UI thread only starts the OS drag.
pub(crate) fn drag_file(
    doc: Box<crate::features::snip::annotate::Document>,
    jpeg: bool,
) -> Task<crate::features::snip::annotate::Message> {
    use crate::features::snip::annotate::{Message, dragout};
    background(move |tx| {
        let _ = tx.unbounded_send(Message::DragReady(dragout::DragReady::new(dragout::make(
            &doc, jpeg,
        ))));
    })
}

/// THE settle timer of a dragged widget: after `drag::SETTLE`, `then(n)` arrives (the move `n`
/// that started it: only the last move's counts).
pub(crate) fn settle<T: Send + 'static>(n: u32, then: fn(u32) -> T) -> Task<T> {
    background(move |tx| {
        std::thread::sleep(crate::shared::widget::drag::SETTLE);
        let _ = tx.unbounded_send(then(n));
    })
}

pub(crate) fn triggers() -> impl Stream<Item = Trigger> {
    stream::iter(TRIGGERS.lock().unwrap().take()).flatten()
}
