# HID traffic fixtures

Each `.trace` file is one device conversation, replayed by the tests so changes to the device
code show up without the hardware plugged in.

- `core/protocols` checks its packet builders produce the recorded requests and its parsers
  decode the recorded replies.
- `core/engine` replays a whole trace through the code that talks to the device (`Replay` in
  `hid_transport.rs`): every write must match the next recorded request byte for byte, and the
  recorded replies are what the code reads back. The one exception is the software ID of a HID++
  feature request (the low nibble of its fourth byte): the app sends each request under a
  different one, so the replay accepts any and answers under the one it was sent.

The format is described at the top of `core/protocols/src/trace.rs`: `>` lines are what the host
wrote, `<` lines what the device sent, `00*12` repeats a byte and `"text"` stands for ASCII.

These traces are reconstructed from the documented HID++ 1.0/2.0, Keychron 4K and Razer Chroma
report formats and the existing parse code; each says so in its header. A capture from real
hardware can replace one as long as the test that uses it still describes what the device did.
Add new files to `FIXTURES` in `trace.rs`; a test fails if one is missing.
