//! Other systems: nothing is captured and the state says so.
use crate::{End, Mode, Owner, Running, Sink, Source, Target, Time, Title};
use std::convert::Infallible;

#[derive(Default)]
pub struct System;

impl Running for Infallible {
    fn answered(&self) -> bool {
        match *self {}
    }
    fn end(&self) {
        match *self {}
    }
    fn ended(&self) -> Option<bool> {
        match *self {}
    }
}

impl Source for System {
    type Picture = Infallible;
    type Running = Infallible;
    fn now(&self) -> Time {
        Time {
            uptime: 0,
            slept: 0,
            wall_ms: 0.0,
        }
    }
    fn supported(&self) -> bool {
        false
    }
    fn permitted(&self) -> bool {
        false
    }
    fn owner(&self, _: u32) -> Result<Owner, End> {
        Err(End::Unsupported)
    }
    fn begin(
        &self,
        _: &Target,
        _: &Title,
        _: Mode,
        _: Sink<Infallible>,
    ) -> Result<Infallible, End> {
        Err(End::Unsupported)
    }
}
