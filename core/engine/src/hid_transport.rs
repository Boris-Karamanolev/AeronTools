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

    use aeron_protocols::hidpp;
    use aeron_protocols::trace::{hex, Exchange, Incoming, Trace};
    use hidapi::{HidError, HidResult};

    use super::HidTransport;

    /// Each write must be the next recorded request, byte for byte; it then queues that request's
    /// recorded replies for the reads that follow. A read with nothing queued times out.
    ///
    /// A HID++ feature request is sent under a different software ID each time, so the ID is the
    /// one thing a write may differ in, and the recorded answer comes back echoing the ID written.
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
            if !hidpp::same_request(&expected, data) {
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
            state.inbox.extend(exchange.replies.into_iter().map(|incoming| match incoming {
                Incoming::Report(report) if expected != data => {
                    Incoming::Report(hidpp::echo_software_id(&expected, &report, hidpp::software_id_of(data)))
                }
                other => other,
            }));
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

    /// A device played by a closure, for what a recorded trace can't say: each write is handed
    /// to it, and the reports it returns are queued for the reads that follow.
    pub(crate) struct Scripted<F> {
        respond: Mutex<F>,
        inbox: Mutex<VecDeque<Vec<u8>>>,
        writes: Mutex<Vec<Vec<u8>>>,
    }

    impl<F: FnMut(&[u8]) -> Vec<Vec<u8>>> Scripted<F> {
        pub(crate) fn new(respond: F) -> Self {
            Self {
                respond: Mutex::new(respond),
                inbox: Mutex::new(VecDeque::new()),
                writes: Mutex::new(Vec::new()),
            }
        }

        /// Every report written so far, in order.
        pub(crate) fn writes(&self) -> Vec<Vec<u8>> {
            self.writes.lock().expect("scripted writes").clone()
        }
    }

    impl<F: FnMut(&[u8]) -> Vec<Vec<u8>>> HidTransport for Scripted<F> {
        fn write(&self, data: &[u8]) -> HidResult<usize> {
            self.writes.lock().expect("scripted writes").push(data.to_vec());
            let reports = (self.respond.lock().expect("scripted device"))(data);
            self.inbox.lock().expect("scripted inbox").extend(reports);
            Ok(data.len())
        }

        fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> HidResult<usize> {
            match self.inbox.lock().expect("scripted inbox").pop_front() {
                None => Ok(0),
                Some(report) => {
                    let n = report.len().min(buf.len());
                    buf[..n].copy_from_slice(&report[..n]);
                    Ok(n)
                }
            }
        }

        fn send_feature_report(&self, data: &[u8]) -> HidResult<()> {
            self.write(data).map(|_| ())
        }

        fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize> {
            self.read_timeout(buf, 0)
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
        fn a_feature_request_matches_under_any_software_id_and_is_answered_under_it() {
            let replay = Replay::new(trace(
                "> 11 01 06 1A 00*16\n< 11 01 08 00 00 C3 00*14\n< 11 01 06 1A 55 00*15\n\
                 > 11 01 09 2A 00*16\n< 11 01 FF 09 2A 05 00*14\n\
                 > 10 FF 83 B5 52 00 00\n< 11 FF 83 B5 52 00*15\n",
            ));
            let mut buf = [0u8; 20];
            let mut written = [0u8; 20];
            written[..4].copy_from_slice(&[0x11, 0x01, 0x06, 0x13]);
            replay.write(&written).unwrap();
            replay.read_timeout(&mut buf, 0).unwrap();
            assert_eq!(buf[..6], [0x11, 0x01, 0x08, 0x00, 0x00, 0xC3], "an event is replayed as recorded");
            replay.read_timeout(&mut buf, 0).unwrap();
            assert_eq!(buf[..5], [0x11, 0x01, 0x06, 0x13, 0x55]);
            written[..4].copy_from_slice(&[0x11, 0x01, 0x09, 0x24]);
            replay.write(&written).unwrap();
            replay.read_timeout(&mut buf, 0).unwrap();
            assert_eq!(buf[..6], [0x11, 0x01, 0xFF, 0x09, 0x24, 0x05]);
            // A register request has no software ID.
            replay.write(&[0x10, 0xFF, 0x83, 0xB5, 0x52, 0x00, 0x00]).unwrap();
            replay.read_timeout(&mut buf, 0).unwrap();
            assert_eq!(buf[..5], [0x11, 0xFF, 0x83, 0xB5, 0x52]);
            replay.assert_done();
        }

        #[test]
        #[should_panic(expected = "write differs from trace line 1")]
        fn a_feature_request_that_differs_beyond_its_software_id_fails_the_test() {
            let replay = Replay::new(trace("> 11 01 06 1A 00*16\n"));
            let mut written = [0u8; 20];
            written[..4].copy_from_slice(&[0x11, 0x01, 0x06, 0x23]);
            assert!(replay.write(&written).is_err());
            replay.assert_done();
        }

        #[test]
        #[should_panic(expected = "never written")]
        fn an_unwritten_request_fails_the_test() {
            Replay::new(trace("> AA\n")).assert_done();
        }
    }
}
