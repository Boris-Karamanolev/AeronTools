//! The four HID calls the device code makes, behind a trait so tests can replay recorded traffic
//! instead of talking to hardware.

use hidapi::{HidDevice, HidResult};

pub trait HidTransport {
    /// Sends an output report. The first byte is the report ID.
    fn write(&self, data: &[u8]) -> HidResult<usize>;
    /// Reads one input report. `timeout_ms` 0 polls and -1 blocks; `Ok(0)` means nothing arrived.
    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize>;
    fn send_feature_report(&self, data: &[u8]) -> HidResult<()>;
    /// `buf[0]` holds the report ID to read.
    fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize>;
}

impl HidTransport for HidDevice {
    fn write(&self, data: &[u8]) -> HidResult<usize> {
        HidDevice::write(self, data)
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        HidDevice::read_timeout(self, buf, timeout_ms)
    }

    fn send_feature_report(&self, data: &[u8]) -> HidResult<()> {
        HidDevice::send_feature_report(self, data)
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize> {
        HidDevice::get_feature_report(self, buf)
    }
}

/// Replays a recorded trace (see `aeron_protocols::trace`) as a device.
#[cfg(test)]
pub(crate) mod replay {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use aeron_protocols::trace::{hex, Exchange, Incoming, Trace};
    use hidapi::{HidError, HidResult};

    use super::HidTransport;

    /// Each write must be the next recorded request, byte for byte; it then queues that request's
    /// recorded replies for the reads that follow. A read with nothing queued times out.
    pub(crate) struct Replay {
        state: Mutex<State>,
    }

    struct State {
        script: VecDeque<Exchange>,
        inbox: VecDeque<Incoming>,
        /// Set by the first unexpected write, so the test fails even if the code ignores the error.
        failure: Option<String>,
    }

    impl Replay {
        pub(crate) fn new(trace: Trace) -> Self {
            let mut script: VecDeque<Exchange> = trace.exchanges.into();
            let mut inbox = VecDeque::new();
            while script.front().is_some_and(|exchange| exchange.request.is_none()) {
                inbox.extend(script.pop_front().expect("checked").replies);
            }
            Self {
                state: Mutex::new(State {
                    script,
                    inbox,
                    failure: None,
                }),
            }
        }

        pub(crate) fn shared(trace: Trace) -> Arc<Self> {
            Arc::new(Self::new(trace))
        }

        /// Appends exchanges, for steps that happen only on some platforms.
        pub(crate) fn then(&self, trace: Trace) {
            let mut state = self.state.lock().expect("replay state");
            for exchange in trace.exchanges {
                match exchange.request {
                    Some(_) => state.script.push_back(exchange),
                    None => panic!("an appended trace can't start with queued reports"),
                }
            }
        }

        /// Fails unless every recorded request was written and every write was recorded.
        pub(crate) fn assert_done(&self) {
            let state = self.state.lock().expect("replay state");
            if let Some(failure) = &state.failure {
                panic!("{failure}");
            }
            if let Some(next) = state.script.front() {
                panic!(
                    "{} recorded request(s) never written; next, from trace line {}: {}",
                    state.script.len(),
                    next.line,
                    hex(next.request.as_deref().unwrap_or_default()),
                );
            }
        }

        fn take(&self, data: &[u8]) -> HidResult<usize> {
            let mut state = self.state.lock().expect("replay state");
            if state.failure.is_some() {
                return Err(replay_error("replay already failed"));
            }
            let Some(next) = state.script.front() else {
                let failure = format!("unexpected write after the trace ended: {}", hex(data));
                state.failure = Some(failure.clone());
                return Err(replay_error(&failure));
            };
            let expected = next.request.clone().unwrap_or_default();
            if expected != data {
                let failure = format!(
                    "write differs from trace line {}\n  expected: {}\n  written:  {}",
                    next.line,
                    hex(&expected),
                    hex(data),
                );
                state.failure = Some(failure.clone());
                return Err(replay_error(&failure));
            }
            let exchange = state.script.pop_front().expect("checked");
            state.inbox.extend(exchange.replies);
            Ok(data.len())
        }

        fn give(&self, buf: &mut [u8]) -> HidResult<usize> {
            let mut state = self.state.lock().expect("replay state");
            match state.inbox.pop_front() {
                None => Ok(0),
                Some(Incoming::Error) => Err(replay_error("recorded read error")),
                Some(Incoming::Report(bytes)) => {
                    let n = bytes.len().min(buf.len());
                    buf[..n].copy_from_slice(&bytes[..n]);
                    Ok(n)
                }
            }
        }
    }

    fn replay_error(message: &str) -> HidError {
        HidError::HidApiError {
            message: message.to_string(),
        }
    }

    impl HidTransport for Replay {
        fn write(&self, data: &[u8]) -> HidResult<usize> {
            self.take(data)
        }

        fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> HidResult<usize> {
            self.give(buf)
        }

        fn send_feature_report(&self, data: &[u8]) -> HidResult<()> {
            self.take(data).map(|_| ())
        }

        fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize> {
            self.give(buf)
        }
    }

    /// Lets a test keep a handle on a replay it gave away, to check it afterwards.
    impl HidTransport for Arc<Replay> {
        fn write(&self, data: &[u8]) -> HidResult<usize> {
            self.as_ref().write(data)
        }

        fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
            self.as_ref().read_timeout(buf, timeout_ms)
        }

        fn send_feature_report(&self, data: &[u8]) -> HidResult<()> {
            self.as_ref().send_feature_report(data)
        }

        fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize> {
            self.as_ref().get_feature_report(buf)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn trace(text: &str) -> Trace {
            Trace::parse(text).unwrap()
        }

        #[test]
        fn replays_queued_reports_then_replies_and_times_out_when_empty() {
            let replay = Replay::new(trace("< 01 02\n> AA\n< 03\n< error\n"));
            let mut buf = [0u8; 8];
            assert_eq!(replay.read_timeout(&mut buf, 0).unwrap(), 2);
            assert_eq!(replay.read_timeout(&mut buf, 0).unwrap(), 0);
            assert_eq!(replay.write(&[0xAA]).unwrap(), 1);
            assert_eq!(replay.read_timeout(&mut buf, 0).unwrap(), 1);
            assert_eq!(buf[0], 0x03);
            assert!(replay.read_timeout(&mut buf, 0).is_err());
            replay.assert_done();
        }

        #[test]
        #[should_panic(expected = "write differs from trace line 1")]
        fn a_write_that_differs_from_the_trace_fails_the_test() {
            let replay = Replay::new(trace("> AA BB\n"));
            assert!(replay.write(&[0xAA, 0xBC]).is_err());
            replay.assert_done();
        }

        #[test]
        #[should_panic(expected = "never written")]
        fn an_unwritten_request_fails_the_test() {
            Replay::new(trace("> AA\n")).assert_done();
        }
    }
}
