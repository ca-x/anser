# blink1rs integration

The server channel and native desktop module use the same blocking Rust adapter and link blink1rs 0.2.0 with its CLI feature disabled. Anser carries one patch that checks the identity of the opened HID handle before sending any command. [Upstream source](https://github.com/todbot/blink1rs/tree/6440cee0be2064f12ce353a5834f4303494039a1) · [Vendored source and checksum](../../vendor/blink1rs/ANSER-PATCH.md)

| Upstream API | Anser behavior | Regression coverage |
| --- | --- | --- |
| `Blink1::list`, `Blink1::open_serial` | Enumerate USB lights and select by serial. Automatic selection uses the first serial. | `discovery_returns_canonical_sorted_unique_serials`, `automatic_and_explicit_selection_open_only_the_chosen_serial` |
| `Blink1::kind`, `Blink1::firmware_version` | Validate support before addressing a single LED. | `single_led_requires_a_supported_generation_and_firmware_before_any_colour_write` |
| `Blink1::fade_led` | Zero-duration writes set or clear an LED. Timed fades implement breathing. Each transient effect finishes dark. | `default_blink_sends_two_bounded_pulses_at_sixty_percent`, `breathe_starts_dark_and_completes_both_fades_on_the_selected_led`, `solid_and_manual_off_each_send_one_immediate_command` |

The adapter scales RGB bytes by the selected brightness. With a total duration of 100–10000 ms, blink and breathe keep their configured phase length until the deadline, and a steady light turns off when the timer expires. Without a duration, transient effects follow the cycle count and a steady light stays on. All effects use volatile commands. A light with an unreadable serial can be absent from discovery, and an explicit serial that cannot be opened fails the delivery.

`cargo test --locked -p blink1rs -p anser-blink1 -p anser-plugin-blink1 --lib` runs the handle identity, driver and channel contract tests. On a Linux mk2 with firmware 2.4, a non-root Anser process delivered all four effects through the notification queue. Independent RGB reads observed the lit and dark phases and the final state.
