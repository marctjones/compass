# Compass Implementation Plan

## Overview

Compass is a **privacy-focused web browser** with integrated Tor support. It is designed as an alternative to Tor Browser, built on the Servo rendering engine.

### Relationship with Rigging

Compass uses the **Rigging** library to embed Servo. Rigging currently provides:

1. A **stable embedding API** (`rigging::embed`: `BrowserBuilder`, `BrowserConfig`, `BrowserEvent`) that insulates Compass from Servo internals
2. **Transport-aware networking** with support for TCP, Unix sockets, and a Tor connector via Corsair
3. **Multi-transport URL format** (`http::tcp://`, `http::unix://`, `http::tor://`)

Guides still describe a `WebView` + `Connector` construction API. That surface is **not** what Rigging exports today. Compass should integrate the `BrowserBuilder` API unless Rigging later replaces it.

```text
+-------------------------------------------------------------+
|                         Compass                              |
|  - Privacy engine (tracker blocking, fingerprint resistance) |
|  - Tor integration via Corsair daemon                        |
|  - Custom privacy-focused UI (not servoshell's egui)         |
+-----------------------------+-------------------------------+
                              | Uses stable API
                              v
+-------------------------------------------------------------+
|                    Rigging Library                           |
|  +-------------------------------------------------------+  |
|  |  embed/ - Stable Embedding API                        |  |
|  |  - BrowserBuilder, BrowserConfig, BrowserEvent        |  |
|  +-------------------------------------------------------+  |
|  +-------------------------------------------------------+  |
|  |  Transport Layer                                      |  |
|  |  - TransportUrl parsing                               |  |
|  |  - TcpConnector, UnixConnector, TorConnector          |  |
|  +-------------------------------------------------------+  |
+-----------------------------+-------------------------------+
                              | Internal implementation
                              v
+-------------------------------------------------------------+
|     Servo engine (patched net component; see fork status)    |
|     Rigging currently builds against a local Servo checkout  |
+-------------------------------------------------------------+
```

### Sister Project: Harbor

Compass shares the Rigging embedding API with **Harbor** (local desktop app framework):

| Feature | Compass | Harbor |
|---------|---------|--------|
| **Purpose** | Privacy web browser | Desktop app framework |
| **Networking** | TCP + Tor (internet access) | Unix sockets only (no internet) |
| **Transport URLs** | `http::tcp://`, `http::tor://` | `http::unix://` |
| **UI** | Privacy-focused (Tor toggle, tracker count) | Minimal/none (app-defined) |
| **External Links** | Ordinary browsing | Open in OS browser |

Harbor already calls `BrowserBuilder` / `run_browser`. Compass has not started that integration.

## Current status

**Phase 1 (Core Library): crate builds and the CLI reports privacy defaults**

- Library modules exist: `config`, `privacy`, `transport`
- `compass` binary loads config and reports privacy defaults; no `chrome/` UI
- `dirs` and `nix` are declared; the broken `rigging/tor` feature is removed until Rigging is a standalone crate
- Browser chrome, Rigging embedding, and Tor UI are not started yet
- README browsing commands such as `compass --tor` wait on embedding

**Phase 2 (Servo Integration via Rigging): not started in Compass; the old “blocked on servoshell fork” note is stale**

Rigging has forked servoshell core, exposed `BrowserBuilder`, and Harbor launches that API. Compass still cannot treat embedding as done:

- Rigging’s Servo crates are a path dependency on `/home/marc/servo`, not a portable git pin
- Headed embedding currently injects `UnixConnector` only; Compass needs TCP and, in Tor mode, Tor
- Harbor’s `main` troubleshooting still reports a blank window after a successful HTTP 200 over Unix sockets (last code work 2026-05-13). Compass rendering depends on that Rigging path.

**Current milestone:** integrate Rigging once Compass can depend on a patched Servo that actually renders. Chrome, embedding, and Tor UI stay later.

## Servo Integration Architecture

### What Parts of Servo Compass Uses

Compass uses Servo as its rendering engine through the Rigging library:

| Component | Purpose | How Used |
|-----------|---------|----------|
| **WebRender** | GPU-accelerated 2D rendering | Renders web content |
| **Stylo** | CSS engine (from Firefox) | Parses and applies CSS styles |
| **Layout** | Page layout engine | Computes element positions and sizes |
| **Script** | JavaScript engine (SpiderMonkey) | Executes page scripts |
| **net** | Networking (patched for Rigging) | HTTP over TCP and Tor transports |

### What Compass Does NOT Use

- **servoshell** - Servo's default shell (egui-based toolbar, tabs, URL bar)
- **minibrowser** - Servo's built-in browser UI

Compass **reimplements its own UI** because:

1. Privacy-focused toolbar (Tor toggle, tracker count, circuit info)
2. Custom navigation handling (route through Tor or block)
3. Privacy indicators (blocked trackers, connection security)
4. Settings UI for privacy/Tor configuration

### Transport URL Format

Rigging extends URL syntax to encode transport information:

```
scheme::transport//authority/path

Examples:
- http::tcp//example.com/        -> Standard TCP connection
- http::tor//example.com/        -> Route through Tor network
- http://example.onion/          -> Auto-detect Tor for .onion domains
- https::tor//check.torproject.org/ -> HTTPS over Tor
```

**Compass-specific behavior (planned):**

- Default transport is TCP
- When Tor mode is enabled, requests use Tor transport
- `.onion` URLs automatically use Tor transport
- User can toggle between TCP and Tor modes via UI

None of this routing is wired in Compass yet. `TransportManager` can start Corsair and switch mode; it does not rewrite URLs or call Rigging.

### Third-Party Libraries Compass Uses Directly

These are future UI/window dependencies. They are not in the current crate. Rigging owns winit/surfman for embedding.

| Library | Version | Purpose |
|---------|---------|---------|
| **winit** | 0.30+ | Window creation (via Rigging today) |
| **surfman** | 0.9+ | GPU surface management (via Rigging) |
| **tokio** | 1.x | Async runtime (already a Compass dependency) |

## Phase 1: Core Library (Current)

### 1.1 Configuration System

- [x] CompassConfig struct
- [x] PrivacyConfig with defaults (privacy features on by default)
- [x] TorConfig for Corsair
- [x] WindowConfig
- [x] NetworkConfig
- [x] TOML parsing (`from_str`, `load`)
- [x] Default config path helper (`CompassConfig::default_path` → `~/.config/compass/config.toml`)
- [x] Load that default path from a CLI or app entry point
- [x] Declare the `dirs` crate (used by `default_path`, missing from `Cargo.toml`)
- [ ] Environment variable support

### 1.2 Privacy Engine

- [x] PrivacyManager struct
- [x] Basic tracker domain blocklist (hardcoded sample domains)
- [x] URL blocking logic
- [x] Cookie blocking logic
- [x] Privacy headers (DNT, GPC)
- [x] FingerprintResistance settings object (flags and spoofed UA/timezone/language/screen)
- [x] HTTPS URL upgrade helper (`maybe_upgrade_url`)
- [ ] Apply those settings inside Servo (canvas, WebGL, headers, blocking)
- [ ] Full blocklist loading
- [ ] Blocklist updates

### 1.3 Transport Manager

- [x] TransportMode enum (Direct, Tor)
- [x] Corsair process spawn and socket wait
- [x] Mode switching (`set_mode` / `enable_tor` / `disable_tor`)
- [x] Declare `nix` (used on Unix shutdown, missing from `Cargo.toml`)
- [ ] Align Corsair socket path with Corsair’s default (`/tmp/servo-sockets/corsair.sock`). Compass default is `/tmp/corsair.sock`
- [ ] Match Corsair’s actual CLI. Compass passes `--socket`; Corsair reads the socket as a positional argument
- [ ] Connection retry logic
- [ ] New identity implementation (`new_identity` currently logs and returns Ok)
- [ ] Status reporting

### 1.4 Crate completeness

- [x] Add a `compass` binary (`src/main.rs`) that loads config (`--config`) and reports privacy defaults
- [ ] Add `--tor` and a URL argument once browsing starts (out of scope until Rigging embedding)
- [x] Remove the `rigging/tor` feature until Rigging can be consumed as a standalone Cargo dependency
- [x] `cargo test` should compile on a clean checkout

## Phase 2: Servo Integration via Rigging

> **No longer blocked on “Rigging must fork servoshell.”** That fork and a headed `BrowserBuilder` exist on Rigging `main`.
>
> **Still required before Compass embedding is real:**
>
> 1. A Servo checkout Compass/Rigging can build without the `/home/marc/servo` path
> 2. Rigging injection of `TcpConnector` / `TorConnector`, not only `UnixConnector`
> 3. Confirmation that the headed Servo window paints page content (Harbor still documents a blank window as of 2026-05-13)
>
> Compass adds its **own** browser chrome on top of Rigging.

### 2.1 Rigging Embedding API

- [ ] Add a Rigging dependency
- [ ] Integrate `rigging::embed::BrowserBuilder`
- [ ] Configure `BrowserConfig` with Compass settings (URL, size, user agent)
- [ ] Handle `BrowserEvent` for navigation, load progress, errors
- [ ] Implement event callback for privacy interception

### 2.2 Network Layer (Rigging Transport)

- [ ] Configure default transport (TCP or Tor based on mode)
- [ ] Request interception for tracker blocking
- [ ] Privacy header injection
- [ ] HTTPS upgrade using `PrivacyManager::maybe_upgrade_url`
- [ ] `.onion` URL detection and Tor routing
- [ ] Do not use `UdsConnector` (that name is Harbor documentation; Rigging exports `UnixConnector`, and Compass should not use Unix-only mode)

### 2.3 Tor Integration (Corsair IPC)

- [x] Start Corsair daemon on Tor mode enable (process management only)
- [ ] Binary IPC from Compass/Rigging during browsing (Rigging has `TorConnector`; Compass does not call it)
- [ ] Circuit management (new identity)
- [ ] Bootstrap progress monitoring (Corsair does not report this yet)

### 2.4 Rendering Hooks

- [ ] Canvas fingerprint protection
- [ ] WebGL fingerprint protection
- [ ] Font enumeration limiting
- [ ] Screen resolution spoofing

These need Servo/Rigging hooks. The `FingerprintResistance` flags alone do not change page behavior.

### 2.5 Window Integration

Rigging already creates the window and runs the event loop. Compass still needs:

- [ ] Launch Rigging from the Compass binary
- [ ] Forward chrome actions (back, reload, navigate) into the embed API
- [ ] Resize handling when the toolbar consumes part of the window

## Phase 3: User Interface (Custom, Not servoshell)

Not started. There is no `chrome/` module.

### 3.1 Privacy-Focused Toolbar

- [ ] Navigation buttons (back, forward, reload)
- [ ] URL bar with security indicator
- [ ] **Tor toggle button** (switch TCP/Tor mode)
- [ ] **Blocked tracker count** badge
- [ ] Menu button

### 3.2 Settings Page

- [ ] Privacy settings UI
- [ ] Tor settings UI (bridges, bootstrap)
- [ ] Network settings UI
- [ ] About page

### 3.3 Privacy Indicators

- [ ] Connection security indicator (HTTPS, HTTP, .onion)
- [ ] **Tor circuit indicator** (entry -> relay -> exit)
- [ ] Blocked tracker count with expandable list
- [ ] Fingerprinting protection status

## Phase 4: Advanced Privacy

### 4.1 Enhanced Fingerprinting Resistance

- [ ] Canvas noise injection
- [ ] WebGL parameter normalization
- [ ] AudioContext protection
- [ ] Battery API blocking
- [ ] Sensor API blocking

### 4.2 Cookie Management

- [ ] First-party isolation
- [ ] Container tabs concept
- [ ] Cookie viewer/editor
- [ ] Clear on exit (config flag exists; nothing clears cookies)

### 4.3 History/Storage

- [ ] Private browsing mode
- [ ] History clearing
- [ ] Cache management
- [ ] Storage quotas

## Phase 5: Tor Features

Blocked on Corsair IPC extensions (new identity, status) and on Compass actually using Tor transport.

### 5.1 Circuit Management

- [ ] New identity button (request via Corsair IPC)
- [ ] Circuit display (entry, relay, exit nodes)
- [ ] Exit node selection (future)

### 5.2 Onion Services

- [ ] .onion URL handling (auto Tor transport)
- [ ] Onion-Location header support
- [ ] Onion icons in URL bar

### 5.3 Bridge Support

- [ ] Bridge configuration UI
- [ ] Built-in bridge list
- [ ] obfs4 support

## Phase 6: Polish

### 6.1 Performance

- [ ] Startup optimization
- [ ] Memory profiling
- [ ] Network performance
- [ ] Rendering performance

### 6.2 Error Handling

- [ ] User-friendly error messages
- [ ] Connection error pages
- [ ] Tor bootstrap progress UI

### 6.3 Accessibility

- [ ] Keyboard navigation
- [ ] Screen reader support
- [ ] High contrast mode

## Milestones

### v0.1.0 - Core Library [IN PROGRESS]

- [x] Configuration system
- [x] Privacy manager
- [x] Transport manager
- [x] Crate builds (`dirs`, `nix`, Rigging feature)
- [x] Runnable CLI
- [ ] Basic Corsair integration that talks IPC, not only process start

### v0.2.0 - Rigging Integration [NEXT, after v0.1.0 crate fixes]

- [ ] Rigging embedding API integration (`BrowserBuilder`, `BrowserConfig`)
- [ ] Window rendering of page content via Rigging/Servo
- [ ] TCP + Tor networking via Rigging transports
- [ ] Basic navigation

### v0.3.0 - Privacy Features

- [ ] Fingerprinting resistance applied in the engine
- [ ] Full tracker blocking
- [ ] Cookie isolation
- [ ] Privacy indicators in UI

### v0.4.0 - Tor Integration

- [ ] Full Corsair integration
- [ ] New identity via IPC
- [ ] Tor status UI
- [ ] Circuit display

### v0.5.0 - User Interface

- [ ] Complete privacy-focused toolbar
- [ ] Settings page
- [ ] Blocked tracker list

### v1.0.0 - Stable Release

- [ ] All core features
- [ ] Performance optimization
- [ ] Documentation complete

## Dependencies

### Current crate (declared)

| Crate | Version | Purpose |
|-------|---------|---------|
| serde | 1.x | Serialization |
| toml | 0.8.x | Config parsing |
| tokio | 1.x | Async runtime |
| log | 0.4.x | Logging |
| env_logger | 0.11.x | Log output |
| url | 2.x | URL parsing |
| thiserror | 1.x | Error handling |
| clap | 4.x | CLI parsing |
| anyhow | 1.x | Config load errors |
| dirs | 5.x | Config directories |
| nix | 0.29.x | Unix SIGTERM when stopping Corsair |

### Not yet a Cargo dependency

| Crate | Purpose |
|-------|---------|
| rigging | Intended embedding library. Current Rigging cannot be consumed from Compass: its manifest inherits a Harbor workspace, and optional Servo path crates at `/home/marc/servo` are resolved even with the `servo` feature off. |

### Documented in the old plan, not in the crate

The previous dependency table listed `rigging` as a path dependency. `Cargo.toml` instead says transport comes from patched Servo and comments out a Servo git dependency on `transport-layer`. The intended stack is Rigging as the library dependency.

## Technical Debt

1. **Rigging is not yet a Cargo dependency** (workspace inheritance and `/home/marc/servo` path crates)
2. **CLI reports privacy status only**; README browsing commands wait on Rigging embedding
3. **Blocklist** is a handful of hardcoded domains
4. **New identity** is a stub
5. **Corsair socket and CLI mismatch** with the Corsair daemon
6. **Docs disagree on the Rigging API** (`WebView` vs `BrowserBuilder`)

## Open Questions

1. How to handle mixed content (HTTP on HTTPS)?
2. Should we implement bookmark sync?
3. What extensions (if any) to support?
4. How to handle WebRTC (leak risk)?
5. Should Compass wait for Rigging’s planned `WebView` API, or integrate `BrowserBuilder` now?

## Testing Strategy

### Unit Tests (exist)

- Config parsing and privacy defaults
- URL blocking, HTTPS upgrade, fingerprint flags
- Transport mode defaults

### Integration Tests (not present)

- Clean `cargo test` after dependency fixes
- Corsair communication
- Transport mode switching
- Privacy header injection
- Rigging embedding API

### Manual Tests

- Fingerprinting test sites (amiunique.org, browserleaks.com)
- Tor connectivity verification (check.torproject.org)
- UI responsiveness
- Memory usage under load

## Contributing

See AGENTS.md for AI assistant guidelines and coding standards.

## Upstream Tracking

Compass builds on Servo via Rigging. Key areas to track:

1. **Rigging** - Embedding API (`BrowserBuilder` today), connector injection, Servo pin
2. **marctjones/servo** - fork used for transport patches; `develop` is not on the remote yet
3. Network stack changes
4. Security fixes
5. WebRender updates

Compass should:

- Depend on Rigging, not on Servo directly
- Test privacy features after Rigging updates
- Report embedding API issues to Rigging
