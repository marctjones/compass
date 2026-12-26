# Upstream Servo Tracking Strategy

## Overview

This document describes how Compass tracks Servo, what Compass needs that upstream Servo does not provide, and how the related projects pin the engine.

Compass is a privacy browser. The user can turn individual transports off. When TCP or UDP is off, that transport stays hard off, including DNS, WebRTC, and QUIC paths that would use it. A Direct/Tor switch is not enough.

Compass depends on Rigging, not on Servo directly. Rigging's distinct feature is embedded extended transports and the extended URL form. Corsair is a temporary Tor process until Arti can be embedded safely in Rigging.

## Repository Relationships

```
┌─────────────────────────────────────────────────────────────────┐
│                    servo/servo (upstream)                        │
│                    - Base browser engine                        │
│                    - Embed API: servo::WebView (0.9.0)          │
│                    - TCP/HTTPS networking                       │
└──────────────────────────┬──────────────────────────────────────┘
                           │ fork
                           ▼
┌─────────────────────────────────────────────────────────────────┐
│                  marctjones/servo (fork)                        │
│                  - main: release branch                         │
│                  - develop: integration branch                  │
│                    4b87d3a, Servo 0.9.0                         │
│                  - Older transport-layer work lives on develop  │
└──────────────────────────┬──────────────────────────────────────┘
                           │ intended engine tree
                           ▼
┌─────────────────────────────────────────────────────────────────┐
│                         Rigging                                  │
│  - Extended transports and extended URL form                    │
│  - Current embed API: BrowserBuilder                            │
│  - Still builds a local Servo checkout at /home/marc/servo      │
│  - Does not build fork develop yet                              │
└──────────────────────────┬──────────────────────────────────────┘
                           │
              ┌────────────┴────────────┐
              ▼                         ▼
┌─────────────────────────┐   ┌─────────────────────────┐
│        Compass          │   │         Harbor          │
│  - Privacy browser      │   │  - Local apps           │
│  - Per-transport off    │   │  - No TCP, UDP, or IP   │
│  - Optional Tor         │   │                         │
│  - Corsair until Arti   │   │                         │
│    embeds in Rigging    │   │                         │
└─────────────────────────┘   └─────────────────────────┘
```

Current crate status: Compass depends on neither Rigging nor Servo. `Cargo.toml` records why Rigging cannot be declared yet.

## Features Missing from Upstream Servo

### 1. Extended transports and the extended URL form

**Status in upstream Servo 0.9.0**: TCP/HTTPS networking. Public embed API is `servo::WebView` / `WebViewBuilder`.

**Status on fork `develop` at `4b87d3a`**: Servo 0.9.0 plus older transport-layer work (`transport_url.rs`, `unix_connector.rs`, `tor_connector.rs`, HTTP loader changes). That Tor path is SOCKS5 to localhost over TCP. Fork `main` is still the November 2025 snapshot.

**Status in Rigging**: Extended URL form and connectors exist in the Rigging crate. Headed embedding currently injects `UnixConnector` only. Rigging's Servo crates are a path dependency on `/home/marc/servo`. Rigging does not build fork `develop` yet. On `develop`, the embed crate is named `servo`, and `ServoBuilder` has no `with_connector`.

| Feature | Upstream 0.9.0 | Fork develop `4b87d3a` | Rigging today |
|---------|----------------|-------------------------|---------------|
| Extended URL form | No | Present (older transport-layer code) | Present (`TransportUrl`) |
| Unix domain sockets | No | Present | `UnixConnector` exported |
| Named pipes | No | Unconfirmed as a finished Compass/Harbor path | Named in the URL form |
| Tor | No | SOCKS5 to `127.0.0.1:9050` or `9150` | Corsair Unix-socket protocol |
| QUIC as a named transport | Engine HTTP/3 is separate | Not the Compass hard-off policy | Named in `Transport` |

**Recommendation**: Keep extended transports and the URL form in Rigging and the fork. Compass applies per-transport hard off on top of that hosting.

Harbor must not use TCP, UDP, or IP. A SOCKS hop on localhost is TCP and IP. Compass TCP-off must refuse ordinary TCP. Whether a local Tor hop counts as TCP is part of choosing one stack: Rigging plus Corsair (Unix socket) or fork `develop` SOCKS5.

### 2. Unix Domain Socket Support

**Status in upstream**: Not the Harbor/Compass product path.

**Status on fork `develop`**: `unix_connector.rs` is present.

**Status in Rigging**: `UnixConnector` is exported. Harbor calls `BrowserConfig::unix_only()`. Rigging's Servo backend does not enforce that field yet.

Harbor's rule is wider than Unix sockets: only transports that are not TCP, UDP, or IP. Named pipes fit that rule and are still unimplemented.

### 3. Privacy Features

**Status in upstream**: Minimal as a privacy product.

**Status in Compass**: Privacy defaults and a CLI status report exist. Fingerprint resistance, tracker blocking, and cookie isolation are not applied inside Servo yet.

| Feature | Upstream | Compass | Notes |
|---------|----------|---------|-------|
| Fingerprint resistance | Minimal | Planned engine hooks | Compass-local |
| Tracker blocking | No | Blocklist logic in the crate | Compass-local |
| Cookie isolation | Partial | Config flags | Compass-local |
| HTTPS-only mode | No | `maybe_upgrade_url` helper | Still obeys hard-off |

### 4. Tor Integration

**Status in upstream**: Out of Servo's scope.

**Status in Compass**: Optional Tor. Current crate can start Corsair and does not route page loads.

**Status of Corsair**: Interim separate process until Arti can be embedded safely in Rigging. The daemon speaks connect-and-relay over a Unix socket. Compass still uses `--socket` and `/tmp/corsair.sock`; Corsair takes a positional path and defaults to `/tmp/servo-sockets/corsair.sock`.

**Recommendation**: Keep Tor local to this project family. Do not document Corsair as a permanent process.

### 5. Embedding

**Status in upstream Servo 0.9.0**: `servo::WebView` and `WebViewBuilder`.

**Status in Rigging**: `BrowserBuilder`, `BrowserConfig`, and `BrowserEvent`. Compass integrates `BrowserBuilder` unless Rigging later exports a replacement. Teach only names the Rigging crate exports.

**Recommendation**: Compass hosts Servo through Rigging so extended transports and the extended URL form stay shared with Harbor. Rigging's distinct feature is those transports and that URL form. Embedding is how they are hosted.

## Tracking Strategy by Project

### marctjones/servo (Fork)

**Integration branch**: `develop` at `4b87d3a`, Servo 0.9.0.

**Release branch**: `main`. Push a release to `main` only when that release is requested.

Finished fork work lands on `develop`. Do not treat the November 2025 `main` snapshot, `transport-layer`, `c0583492d60`, or a missing `develop` branch as the current engine.

Rigging still needs a portable pin of this tree. Until then it builds `/home/marc/servo`.

### Compass (Browser)

**Tracking approach**: Depend on Rigging, not on Servo directly.

```toml
# Intended, not declared in the current crate
[dependencies]
rigging = { git = "https://github.com/marctjones/rigging" }
```

Compass should:

- Follow Rigging's embed API (`BrowserBuilder` today)
- Follow the Servo fork pin that Rigging actually builds
- Test privacy features and per-transport hard off after Rigging updates
- Report hosting and transport issues to Rigging

### Rigging

**Tracking approach**: Rigging hosts Servo. It is not independent of Servo.

Current status:

- Path crates under `/home/marc/servo`
- Headed path injects `UnixConnector` only
- Does not build fork `develop` at `4b87d3a`

When the fork pin moves, rebuild Rigging, then Compass and Harbor.

### Corsair (interim Tor process)

**Tracking approach**: Independent of Servo while it remains a separate process.

Corsair tracks Arti and the IPC protocol. Retire the process when Arti can be embedded safely in Rigging.

### Harbor (Local App Framework)

**Tracking approach**: Uses Rigging, not Servo directly.

Harbor supports only transports that are not TCP, UDP, or IP. `unix_only()` is not enforced by Rigging yet.

## What to Implement vs. Wait

### Implement in this project family

| Feature | Reason |
|---------|--------|
| Extended URL form | Rigging's distinct feature |
| Per-transport hard off in Compass | Product rule, including DNS, WebRTC, and QUIC |
| Unix sockets and other non-TCP/UDP/IP transports | Harbor boundary |
| Optional Tor | Compass product; Corsair only until Arti embeds in Rigging |
| Fingerprint resistance and tracker blocking | Compass privacy product |

### Wait for engine work

| Feature | Status |
|---------|--------|
| Rigging build of fork `develop` `4b87d3a` | Not done |
| Headed paint of page content | Harbor still records a blank window after HTTP 200 |
| WebGPU / WebXR / performance | Follow Servo |
| Security fixes | Take from upstream through the fork |

## Merge Strategy for Security Fixes

When upstream Servo publishes security fixes:

1. Review the fix
2. Apply it on the fork integration branch `develop`
3. Rebuild Rigging against that pin
4. Update Compass after Rigging

## Version Pinning

### Current pins

| Project | Pin today |
|---------|-----------|
| marctjones/servo `develop` | `4b87d3a`, Servo 0.9.0 |
| Rigging | Local `/home/marc/servo`, not that `develop` pin |
| Compass | No Rigging or Servo dependency in the current crate |

Do not pin Compass to fork `main` or `transport-layer`.

### When to Update Pins

- **Security fix**: Immediately
- **Rigging can build `develop`**: Move Rigging, then Compass
- **Regular maintenance**: When the integration branch moves

## Monitoring

### Watch These Areas

1. **components/net/**: Network stack, DNS, and transport dispatch
2. **components/script/**: Privacy-relevant APIs, WebRTC
3. **components/servo/**: Embed API (`WebView` on Servo 0.9.0)
4. **Rigging `src/lib.rs`**: Names Compass may document
5. **QUIC / HTTP/3**: UDP hard off

### Servo Communication Channels

- GitHub Issues: https://github.com/servo/servo/issues
- Zulip Chat: https://servo.zulipchat.com/
- Blog: https://servo.org/blog/

Do not send patches, issues, or comments to upstream `servo/servo` unless that is explicitly requested.

## Summary

| Project | Tracks | Strategy |
|---------|--------|----------|
| marctjones/servo | servo/servo | `develop` is integration (`4b87d3a`, 0.9.0); `main` is release |
| Rigging | marctjones/servo | Must move off `/home/marc/servo` onto `develop` |
| Compass | Rigging | Depend on Rigging; per-transport hard off |
| Corsair | Arti | Interim process until Arti embeds in Rigging |
| Harbor | Rigging | No TCP, UDP, or IP |
