# Compass Design Document

## Overview

Compass is a privacy-focused web browser. The user can turn individual transports off. When TCP or UDP is off, that transport stays hard off, including DNS, WebRTC, and QUIC paths that would use it.

Compass adds browser chrome, privacy defaults, and that transport policy on top of Rigging. Rigging's distinct feature is embedded extended transports and the extended URL form. Compass uses Rigging to host those transports in a full browser.

Until Arti can be embedded safely in Rigging, Tor connectivity goes through the Corsair process.

## Vision

Create a modern, privacy-respecting browser that:

- Lets the user decide which transports may run
- Keeps a disabled transport closed on every path that would use it
- Implements strong fingerprinting resistance and tracker blocking
- Offers a clean, simple user interface
- Maintains compatibility with modern web standards on the transports the user leaves on

## Goals

1. **Per-transport control**: The user can turn each transport off
2. **Hard off**: TCP or UDP turned off stays unused, including DNS, WebRTC, and QUIC
3. **Privacy first**: Strong defaults that protect user privacy
4. **Optional Tor**: Tor routing when the user enables it, through Corsair for now
5. **Modern engine**: Servo, hosted through Rigging
6. **User control**: Privacy and transport settings can be customized
7. **Simplicity**: Clean interface, minimal complexity

## Non-Goals

1. General-purpose replacement for Chromium or Firefox
2. 100% website compatibility
3. Every Tor Browser feature on day one
4. Harbor's local-app boundary (Harbor uses only transports that are not TCP, UDP, or IP)

## Product Rules

### Per-transport switches

A Direct/Tor switch is not the product. Compass exposes a switch for each transport the browser can use. Tor routing can still be enabled, and that choice is separate from turning TCP or UDP off.

Typical transports:

| Transport | Role in Compass | Off means |
|-----------|-----------------|-----------|
| TCP | Ordinary `http://` and `https://` page loads, TCP DNS, DoH over HTTPS, TCP WebRTC candidates | No TCP sockets for browsing, DNS, WebRTC, or other engine paths |
| UDP | DNS over UDP, WebRTC, QUIC / HTTP/3 | No UDP sockets, including those non-HTTP paths |
| Tor | Anonymous routing when enabled | Tor paths stay closed; `.onion` loads fail if Tor is off |
| Unix sockets and named pipes | Local transports Rigging can name in the extended URL form | Off when the user disables them |

### Hard off

When the user turns TCP off:

- Ordinary `https://example.com/` fails
- DNS that would use TCP fails
- WebRTC candidates that would use TCP fail
- The engine must not open TCP because Tor failed, because a connector failed, or because a page asked for it

When the user turns UDP off:

- UDP DNS fails
- WebRTC UDP paths fail
- QUIC / HTTP/3 fails
- The engine must not open UDP as a fallback from another transport

A request that needs a disabled transport fails. Compass does not silently use that transport.

Tor, while Corsair is a separate process, reaches Corsair over a Unix socket. That local hop is Unix-socket traffic. Public-web TCP and UDP remain subject to the hard-off switches.

### Rigging

Compass embeds through Rigging. The current Rigging crate exports `BrowserBuilder`, `BrowserConfig`, and `BrowserEvent`, plus transport types such as `Transport` and `TransportUrl`. Compass integrates that `BrowserBuilder` API.

Rigging's distinct feature is:

- Extended transports (TCP, UDP/QUIC, Unix sockets, named pipes, Tor, and others Rigging names)
- The extended URL form, for example `http::tcp//example.com/`, `https::tor//check.torproject.org/`, and `http::unix///tmp/app.sock/`

Embedding is how Compass hosts those transports. Compass adds its own toolbar, tabs, and bookmarks. Compass does not put browser chrome into Rigging, and Compass does not embed Servo directly.

### Corsair

Corsair is a temporary separate process. It keeps Arti out of the Rigging/Servo process until Arti can be embedded safely in Rigging. When that embedding is safe, Corsair is no longer required as its own process.

Until then, Compass (through Rigging) talks to Corsair for Tor. The current Compass crate can start a Corsair process. Browsing over Tor is not wired yet.

### Servo fork pin

The Servo fork integration branch is `develop` at `4b87d3a`, which is Servo 0.9.0. Rigging does not build that tree yet. Rigging still uses a local Servo checkout. Compass depends on neither Rigging nor Servo in the current crate.

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                     Compass Browser                          │
├─────────────────────────────────────────────────────────────┤
│                                                              │
│  ┌──────────────────────────────────────────────────────┐   │
│  │                    Browser Shell                      │   │
│  │  - Window, tabs, navigation, settings                 │   │
│  │  - Per-transport switches                             │   │
│  └──────────────────────────────────────────────────────┘   │
│                              │                               │
│  ┌───────────────────┐  ┌────┴────────────────────────────┐ │
│  │  Privacy Engine   │  │     Rigging (BrowserBuilder)    │ │
│  │                   │  │                                 │ │
│  │ - Fingerprint     │  │  - Extended transports          │ │
│  │   resistance      │  │  - Extended URL form            │ │
│  │ - Tracker         │  │  - Servo 0.9.0 via fork develop │ │
│  │   blocking        │  │                                 │ │
│  │ - Cookie          │  │                                 │ │
│  │   isolation       │  └─────────────────────────────────┘ │
│  └───────────────────┘                                      │
│                              │                               │
│  ┌───────────────────────────┴──────────────────────────┐   │
│  │         Transport policy (hard off when disabled)     │   │
│  │                                                       │   │
│  │   TCP    UDP/QUIC    Tor     Unix / named pipe        │   │
│  │                       │                               │   │
│  │                       ▼                               │   │
│  │              Corsair (interim Tor process)            │   │
│  └──────────────────────────────────────────────────────┘   │
│                                                              │
└─────────────────────────────────────────────────────────────┘
```

## Component Design

### Browser Shell

The main application hosts Rigging and provides UI:

```rust
pub struct CompassBrowser {
    config: CompassConfig,
    privacy: PrivacyManager,
    transports: TransportPolicy,
    // Rigging BrowserBuilder integration
}
```

### Privacy Engine

Manages privacy-related features:

```rust
pub struct PrivacyManager {
    config: PrivacyConfig,
    blocked_domains: HashSet<String>,
}

impl PrivacyManager {
    pub fn should_block_url(&self, url: &str) -> bool;
    pub fn should_block_cookie(&self, domain: &str, third_party: bool) -> bool;
    pub fn get_privacy_headers(&self) -> Vec<(String, String)>;
    pub fn get_fingerprint_resistance(&self) -> FingerprintResistance;
}
```

### Transport Policy

Holds the user's per-transport switches and applies hard-off rules:

```rust
pub struct TransportPolicy {
    tcp: bool,
    udp: bool,
    tor: bool,
    // other transports the user can disable
}

impl TransportPolicy {
    pub fn set_enabled(&mut self, transport: Transport, enabled: bool);
    pub fn allows(&self, transport: Transport) -> bool;
    pub fn allows_dns(&self) -> bool;    // false when the DNS path's transport is off
    pub fn allows_webrtc(&self) -> bool; // false for ICE paths whose transport is off
    pub fn allows_quic(&self) -> bool;   // false when UDP is off
}
```

The current crate still has `TransportMode` as `Direct` or `Tor`. That routing mode is existing code. The product design is the per-transport policy above.

## Privacy Features

### Fingerprint Resistance

Compass implements multi-layer fingerprint protection:

| Layer | Technique | Effect |
|-------|-----------|--------|
| Canvas | Noise injection | Randomizes canvas fingerprint |
| WebGL | Parameter normalization | Common WebGL values |
| Audio | Noise addition | Prevents AudioContext fingerprinting |
| Fonts | Limit enumeration | Reduce font fingerprint surface |
| Screen | Fixed resolution | Report common 1920x1080 |
| Timezone | UTC only | Prevent timezone fingerprinting |
| Language | en-US | Standardized language |
| User Agent | Normalized | Common Firefox UA |

### Tracking Protection

1. **Domain Blocklist**: Known tracker domains blocked
2. **Cookie Isolation**: Third-party cookies blocked by default
3. **Referrer Policy**: Strict referrer trimming
4. **Headers**: DNT and GPC sent automatically

### HTTPS-Only Mode

- HTTP requests upgraded to HTTPS when the chosen transport can carry HTTPS
- User warning for sites without HTTPS
- Exception list for compatibility
- HTTPS upgrade still obeys hard-off: it must not open TCP or UDP when that transport is off

## Tor Integration

### Corsair until Arti can live in Rigging

Arti and Servo's Stylo have had conflicting trait implementations that overflow the compiler. Corsair isolates Arti in another process while that remains true. The separate process lasts only until Arti can be embedded safely in Rigging.

### Connection Flow

```
User navigates to URL
         │
         ▼
┌─────────────────────┐
│  Transport policy   │
│  (per-transport     │
│   switches)         │
└─────────┬───────────┘
          │
          ▼
   transport required
   by the URL / engine
          │
    ┌─────┴──────┬────────────┬──────────┐
    ▼            ▼            ▼          ▼
  TCP off?    UDP off?     Tor off?   other off?
    │            │            │          │
    ▼            ▼            ▼          ▼
  refuse      refuse       refuse     refuse
  TCP, TCP    UDP DNS,     Tor        that
  DNS, DoH,   WebRTC,      paths      transport
  TCP WebRTC  QUIC
          │
          ▼
   allowed transport
          │
          ▼
    ┌─────────────┐
    │   Website   │
    └─────────────┘
```

If the URL needs Tor and Tor is enabled, Rigging uses the interim Corsair process. If Tor cannot complete the request, Compass reports the failure. It does not open TCP or UDP when those transports are off.

### New Identity

When the user requests a new identity, and Tor is in use:

1. Ask the current Tor path for a new identity (Corsair IPC while Corsair is the process)
2. Clear Tor circuits
3. Clear browser state (cookies, etc.)
4. Notify the user of completion

The current `new_identity` implementation logs and returns success. Corsair's daemon does not yet handle a new-identity message.

## Configuration System

### Config Sources (Priority Order)

1. Command-line arguments
2. Config file (`~/.config/compass/config.toml`)
3. Environment variables (`COMPASS_*`)
4. Compiled defaults

### Config Structure

```rust
pub struct CompassConfig {
    pub privacy: PrivacyConfig,
    pub tor: TorConfig,
    pub window: WindowConfig,
    pub network: NetworkConfig,
}
```

The current `NetworkConfig` still names `default_transport` as `tcp` or `tor`. The product design needs explicit on/off flags per transport, including TCP and UDP, so hard-off policy has a place in config.

## User Interface

### Toolbar

```
┌────────────────────────────────────────────────────────────────┐
│ ◀ ▶ ⟳  │ 🔒 https://example.com              │ TCP UDP TOR ☰ │
└────────────────────────────────────────────────────────────────┘
     │                    │                         │  │  │   │
     │                    │                         │  │  │   └─ Menu
     │                    │                         │  │  └──── Tor routing
     │                    │                         │  └─────── UDP on/off
     │                    │                         └────────── TCP on/off
     │                    └──────────────────────────────────── URL bar
     └───────────────────────────────────────────────────────── Nav buttons
```

The current crate has no chrome yet. A Tor-only toggle would miss UDP, DNS, WebRTC, and QUIC.

### Privacy Indicator

- Strong privacy: disabled transports stay closed, remaining protections on
- Mixed: some transports or protections disabled by the user
- Open: TCP and UDP on, Tor off, protections reduced

## Security Model

### Threat Model

Compass protects against:

- Website tracking
- Browser fingerprinting
- Network surveillance (when Tor is on and allowed)
- Third-party cookie tracking
- Accidental use of a transport the user turned off, including DNS, WebRTC, and QUIC

Compass does not protect against:

- Malware on the user's device
- Physical device access
- Targeted attacks by well-resourced adversaries

### Process Isolation

```
┌─────────────┐   ┌─────────────┐   ┌─────────────┐
│   Compass   │   │   Corsair   │   │   Harbor    │
│  (Browser)  │   │ (Tor, now)  │   │ (local apps)│
│             │   │             │   │             │
│ User-level  │   │ Until Arti  │   │ No TCP, UDP,│
│             │   │ fits Rigging│   │ or IP       │
└─────────────┘   └─────────────┘   └─────────────┘
```

Harbor is a sibling product. It uses Rigging for local apps whose transports are not TCP, UDP, or IP, such as Unix sockets. Compass is the privacy browser and can use internet transports the user leaves on.

## Future Extensions

1. **Per-Site Settings**: Override privacy and transport settings per domain
2. **Private Tabs**: Temporary sessions with extra isolation
3. **Bookmark Sync**: Encrypted bookmark synchronization
4. **Extension Support**: Limited, privacy-vetted extensions
5. **Onion Services**: Browse `.onion` sites when Tor is on
6. **Bridge Support**: Tor bridge configuration
7. **Embed Arti in Rigging**: Retire the Corsair process when that embedding is safe

## Comparison with Tor Browser

| Feature | Compass | Tor Browser |
|---------|---------|-------------|
| Engine | Servo via Rigging | Firefox |
| Transports | User can turn each transport off | Built to stay on Tor |
| Tor | Optional; Corsair until Arti embeds in Rigging | tor daemon |
| Fingerprinting | Planned resistance | Comprehensive standardization |
| Extensions | None yet | Limited |
| Maturity | Early library and CLI | Established |
