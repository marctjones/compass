# Compass 🧭

Privacy-focused web browser built on the Servo engine. The user can turn individual transports off.

## Overview

Compass is a privacy-first web browser that combines:
- **Servo Engine**: Hosted through Rigging. Fork integration branch is `develop` at `4b87d3a` (Servo 0.9.0)
- **Per-transport control**: Each transport can be turned off. TCP or UDP off is hard off, including DNS, WebRTC, and QUIC
- **Tor Integration**: Optional Tor routing. Corsair is the Tor process only until Arti can be embedded safely in Rigging
- **Privacy by Default**: Fingerprint resistance, tracker blocking, cookie isolation
- **Extended transports**: Rigging's extended transports and extended URL form

## Features

### Privacy Protection
- **Fingerprint Resistance**: Spoofs canvas, WebGL, audio context, and other fingerprinting vectors
- **Tracker Blocking**: Blocks known tracking domains
- **Third-Party Cookie Blocking**: Prevents cross-site tracking
- **HTTPS-Only Mode**: Automatically upgrades insecure connections
- **Do Not Track / GPC**: Sends privacy preference signals

### Transport control
- **Per-transport switches**: Turn TCP, UDP, Tor, and other transports off independently
- **Hard off**: Disabled TCP or UDP stays unused on HTTP, DNS, WebRTC, and QUIC
- **Extended URL form**: Rigging URLs such as `http::tcp//`, `https::tor//`, and `http::unix:///`

### Tor Integration
- **Optional Tor**: Enable Tor routing separately from the TCP and UDP switches
- **Corsair Daemon**: Interim Tor process with binary IPC, until Arti can be embedded safely in Rigging
- **New Identity**: Request fresh Tor circuits on demand
- **Per-Tab Isolation**: Optional new identity per tab

### Network
- **Rigging transports**: Extended transports and the extended URL form
- **DNS over HTTPS**: Encrypted DNS queries while TCP is on (DoH uses TCP)
- **Connection Pooling**: Efficient resource usage on transports left on

## Quick Start

### Installation

```bash
# Clone and build
git clone https://github.com/marctjones/compass
cd compass
cargo build --release

# Install Corsair for Tor support (optional)
cargo install --git https://github.com/marctjones/corsair
```

### Configuration

Create `~/.config/compass/config.toml`:

```toml
[privacy]
fingerprint_resistance = true
block_third_party_cookies = true
https_only = true

[tor]
enabled = false  # Enable for Tor by default
corsair_socket = "/tmp/corsair.sock"
auto_start_corsair = true

[window]
width = 1280
height = 800

[network]
dns_over_https = true
doh_server = "https://cloudflare-dns.com/dns-query"
```

### Running

`compass` opens a window on DuckDuckGo, with TCP and UDP off, and with file, Tor, and Unix on.
Ordinary pages leave through Tor, so the homepage uses DuckDuckGo's onion.
Text in the address bar that is not a URL searches DuckDuckGo HTML results. A new tab opens
the same homepage. The toolbar has Back, Forward, Reload, the
URL bar, sticky host, and view-source. Egress, protocol, and security rows
turn file, Tor, Unix, pipe, TCP, UDP, WebRTC, http, https, ws, and wss on or
off, and keep the HTTPS and WSS secure sessions on unless the user turns them
off. A switch that is off stays off and is not used as a fallback. Turning
https off refuses an https load. The wheel scrolls the page. Alert, confirm,
prompt, and `<select>` dropdowns appear in the window and wait for the user.
A failed document load is named in the toolbar. The address bar, link hover,
and view-source show the egress actually used. A transport readout lists the
current policy. Sticky host starts on.

```bash
# Open the Compass window on DuckDuckGo with TCP off
compass

# Open a URL
compass https://example.com/

# Start with TCP on
compass --tcp https://example.com/

# Print privacy defaults and exit
compass --status
```

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                     Compass Browser                          │
├─────────────────────────────────────────────────────────────┤
│                                                              │
│  ┌──────────────────┐         ┌──────────────────────────┐  │
│  │    Browser UI    │         │      Privacy Engine      │  │
│  │  (chrome in      │         │  - Per-transport switches│  │
│  │   Compass)       │         │  - Hard off: TCP, UDP    │  │
│  │  - Tab management│         │  - Fingerprint resist    │  │
│  │  - Navigation    │         │  - Cookie isolation      │  │
│  │  - Bookmarks     │         │                          │  │
│  └──────────────────┘         └──────────────────────────┘  │
│                                                              │
│  ┌──────────────────────────────────────────────────────┐   │
│  │         Rigging extended transports (BrowserBuilder)  │   │
│  │   TCP / UDP / QUIC / Tor (Corsair until Arti embeds)  │   │
│  └──────────────────────────────────────────────────────┘   │
│                                                              │
└─────────────────────────────────────────────────────────────┘
```

## Related Projects

- [Servo](https://github.com/servo/servo) - The browser engine
- [marctjones/servo](https://github.com/marctjones/servo) - Fork; `develop` at `4b87d3a`, Servo 0.9.0
- [Corsair](https://github.com/marctjones/corsair) - Interim Tor process until Arti embeds in Rigging
- [Rigging](https://github.com/marctjones/rigging) - Extended transports and extended URL form
- [Harbor](https://github.com/marctjones/harbor) - Local apps with no TCP, UDP, or IP

## Building from Source

### Prerequisites

- Rust 1.75+
- Servo dependencies (see [Servo build instructions](https://servo.org/building/))

### Build

```bash
# Debug build
cargo build

# Release build
cargo build --release

# With Tor support
cargo build --release --features tor
```

## Privacy Settings Reference

| Setting | Default | Description |
|---------|---------|-------------|
| `fingerprint_resistance` | `true` | Spoof browser fingerprint |
| `block_third_party_cookies` | `true` | Block cross-site cookies |
| `clear_cookies_on_exit` | `false` | Delete cookies when closing |
| `clear_history_on_exit` | `false` | Delete history when closing |
| `do_not_track` | `true` | Send DNT header |
| `block_trackers` | `true` | Block known tracking domains |
| `https_only` | `true` | Force HTTPS connections |

## Tor Settings Reference

| Setting | Default | Description |
|---------|---------|-------------|
| `enabled` | `false` | Enable Tor by default |
| `corsair_socket` | `/tmp/corsair.sock` | Corsair daemon socket |
| `auto_start_corsair` | `true` | Start Corsair automatically |
| `new_identity_per_tab` | `false` | New circuit per tab |

## License

Mozilla Public License 2.0 (MPL-2.0)

## Security

For security issues, please see [SECURITY.md](SECURITY.md).
