//! Кадры из потока псевдотерминала в окно. Свой ящик вместо опроса по таймеру: пока агент молчит, окно не просыпается.
use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use bdvr_desk::session::Frame;

#[derive(Default)]
pub struct Mail(Mutex<Box>);

#[derive(Default)]
struct Box {
    frames: VecDeque<Frame>,
    waker: Option<Waker>,
    closed: bool,
}

impl Mail {
    fn lock(&self) -> MutexGuard<'_, Box> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `false` — принимать больше некому.
    pub fn send(&self, frame: Frame) -> bool {
        let mut held = self.lock();
        if held.closed {
            return false;
        }
        held.frames.push_back(frame);
        if let Some(waker) = held.waker.take() {
            waker.wake();
        }
        true
    }

    pub fn close(&self) {
        self.lock().closed = true;
    }

    pub async fn next(&self) -> Frame {
        poll_fn(|cx| {
            let mut held = self.lock();
            match held.frames.pop_front() {
                Some(frame) => Poll::Ready(frame),
                None => {
                    held.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}
