use super::*;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
type Key = (Id, Id, Id);
pub(super) struct Right(Key);
pub(super) struct Sent(Key);
pub(super) struct Seal(Key, Outcome);
pub(super) struct Owner(Key, Option<Receiver<(Timing, Check, Check)>>);
impl Right {
    pub(super) fn with(run: Id, item: Id, nonce: Id) -> Self {
        Self((run, item, nonce))
    }
    pub(super) fn key(&self) -> Key {
        self.0
    }
    pub(super) fn unused(self) -> Owner {
        Owner(self.0, None)
    }
    pub(super) fn hand(self) -> Sent {
        Sent(self.0)
    }
}
impl Sent {
    pub(super) fn invoke(self, requests: &mut Vec<Id>) -> (Owner, Sender<(Timing, Check, Check)>) {
        requests.push(self.0 .1);
        let (tx, rx) = channel();
        (Owner(self.0, Some(rx)), tx)
    }
}
impl Owner {
    pub(super) fn finish(self) -> Option<Seal> {
        let result = match self.1 {
            None => Outcome::NotSent,
            Some(rx) => {
                let Ok((
                    Timing::NoStop | Timing::AfterDecision | Timing::AfterRecord,
                    Check::Yes,
                    Check::Yes,
                )) = rx.try_recv()
                else {
                    return None;
                };
                if rx.try_recv() != Err(TryRecvError::Disconnected) {
                    return None;
                }
                Outcome::Known
            }
        };
        Some(Seal(self.0, result))
    }
}
impl Seal {
    pub(super) fn consume(self, key: Key) -> Option<Outcome> {
        (self.0 == key).then_some(self.1)
    }
}
