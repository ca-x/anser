# Anser's blink1rs source

This directory contains the MIT-licensed library, CLI source, README and license from the published `blink1rs 0.2.0` archive. Its original manifest (`Cargo.toml.orig`) is kept here as `Cargo.toml`. The archive SHA-256 is `e6ba584c5565087a6692bbfa14f82d0606e2f60daf4e346b5b382e41862cfb60` and its upstream commit is `6440cee0be2064f12ce353a5834f4303494039a1`. [Archive](https://static.crates.io/crates/blink1rs/blink1rs-0.2.0.crate) · [Upstream source](https://github.com/todbot/blink1rs/tree/6440cee0be2064f12ce353a5834f4303494039a1)

Anser's local change in `src/device.rs` reads the identity from the newly opened HID handle before constructing a controller. A device with a different vendor, product or serial, or an unreadable identity, returns `Error::NotFound`. This keeps USB path reuse from directing a notification to another device. The unit test supplies a mismatched handle identity for an unchanged listing and records outgoing HID reports.
