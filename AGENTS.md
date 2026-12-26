# AI Agent Development Guide for Compass

This document provides instructions for AI coding assistants (Claude Code, Gemini, Cursor, etc.) working on the Compass privacy-focused browser.

**IMPORTANT**: Read this ENTIRE document before writing any code. Pay special attention to the "Common Mistakes to Avoid" section.

## Before Starting Any Work

**ALWAYS read `IMPLEMENTATION_PLAN.md` first** to understand:
- Current project status (what's complete, what's in progress)
- What phases are blocked and why
- The specific next tasks to work on
- Detailed step-by-step implementation plans

The implementation plan has checkboxes showing exactly where we left off.

## Project Overview

**Compass** is a privacy-focused web browser that:
- Lets the user turn individual transports off
- Keeps TCP or UDP hard off when the user disables them, including DNS, WebRTC, and QUIC paths that would use that transport
- Uses **Rigging** to host Servo, extended transports, and the extended URL form
- Adds **browser chrome** on top (toolbar, tabs, bookmarks)
- Uses **Corsair** for Tor only until Arti can be embedded safely in Rigging
- Implements **privacy protections** (fingerprint resistance, tracker blocking)

A Direct/Tor switch is not enough. Tor routing can be a separate choice. Each transport still has its own on/off control.

### How Compass Relates to Rigging and Harbor

```
┌─────────────────────────────────────────────────────────────────┐
│                    APPLICATIONS                                  │
├─────────────────────────────┬───────────────────────────────────┤
│         HARBOR              │           COMPASS                  │
│  - No browser chrome        │  - Full browser chrome ◄── THIS   │
│  - Backend management       │  - Per-transport on/off            │
│  - No TCP, UDP, or IP       │  - Optional Tor routing            │
│  - Local apps (Unix sockets │  - Privacy browser                 │
│    and similar)             │                                    │
└─────────────────────────────┴───────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                    RIGGING                                       │
│  Distinct feature:                                               │
│  - Embedded extended transports                                  │
│  - Extended URL form (http::tcp://, http::unix:///, http::tor://)│
│  Current crate API: BrowserBuilder, BrowserConfig, BrowserEvent  │
│  NO browser chrome (Compass adds this)                           │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│         marctjones/servo develop @ 4b87d3a (Servo 0.9.0)         │
│  Rigging does not build this tree yet                            │
│  - WebRender, Stylo, Layout, Script, etc.                       │
└─────────────────────────────────────────────────────────────────┘
```

**Key insight**: Rigging's distinct feature is extended transports and the extended URL form. Compass hosts those transports in a browser and adds chrome. Harbor uses Rigging for local apps that stay off TCP, UDP, and IP.

## What Compass IS vs IS NOT

| Compass IS | Compass IS NOT |
|------------|----------------|
| A privacy browser | A general-purpose browser |
| A browser where each transport can be turned off | A Direct/Tor-only switch |
| Using Rigging's current embed API (`BrowserBuilder`) | Embedding Servo directly |
| Adding browser chrome in Compass | Modifying Rigging's core |
| Optional Tor, with Corsair only until Arti fits in Rigging | A permanent Corsair process |
| A full browser with UI | A chromeless app framework |
| A browser that may use TCP or UDP when the user leaves them on | Harbor (Harbor stays off TCP, UDP, and IP) |

## Repository Structure

Current crate:

```
compass/
├── Cargo.toml
├── src/
│   ├── lib.rs
│   ├── main.rs          # CLI: load config, print privacy defaults
│   ├── config.rs
│   ├── privacy.rs
│   └── transport.rs     # Direct/Tor routing mode and Corsair process start
├── tests/
├── README.md
├── DESIGN.md
└── IMPLEMENTATION_PLAN.md
```

Planned, not in the tree yet: `app.rs`, `chrome/` (toolbar, tabs, bookmarks), and `tor.rs`.

Compass does not depend on Rigging in this crate revision. `Cargo.toml` records why.

## Related Projects

| Project | Purpose | Relationship |
|---------|---------|--------------|
| [Rigging](https://github.com/marctjones/rigging) | Extended transports, extended URL form, Servo hosting | Intended library dependency |
| [Corsair](https://github.com/marctjones/corsair) | Interim Tor process | Runtime dependency until Arti embeds in Rigging |
| [Harbor](https://github.com/marctjones/harbor) | Local apps with no TCP, UDP, or IP | Sibling (also uses Rigging) |
| [marctjones/servo](https://github.com/marctjones/servo) | Servo fork; `develop` at `4b87d3a`, Servo 0.9.0 | Engine tree Rigging is meant to consume |
| [Servo](https://github.com/servo/servo) | Upstream browser engine | Via the fork and Rigging |

## Coding Standards

### Rust Guidelines
- **Edition**: Rust 2021
- **Async Runtime**: Tokio
- **Error Handling**: `thiserror` for library, `anyhow` for CLI
- **Configuration**: `serde` with TOML
- **Logging**: `log` crate with `env_logger`

### Code Style
```rust
// Good: Privacy-first defaults
impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            fingerprint_resistance: true,  // On by default
            block_third_party_cookies: true,
            https_only: true,
            do_not_track: true,
        }
    }
}

// Good: each transport can be disabled; off is hard off
pub struct TransportPolicy {
    pub tcp: bool,
    pub udp: bool,
    pub tor: bool,
}

impl TransportPolicy {
    pub fn allows_tcp(&self) -> bool {
        self.tcp
    }

    pub fn allows_udp(&self) -> bool {
        self.udp
    }
}

// Existing crate code still has Direct/Tor routing. Keep that status
// accurate in the plan. New work implements per-transport policy.
```

### Privacy Patterns
```rust
// Good: Fingerprint spoofing
pub struct FingerprintResistance {
    pub spoof_canvas: bool,
    pub spoof_webgl: bool,
    pub normalize_user_agent: bool,
    pub screen_resolution: Option<(u32, u32)>,
}

// Good: URL blocking
pub fn should_block_url(&self, url: &str) -> bool {
    if !self.config.block_trackers {
        return false;
    }
    self.blocked_domains.iter().any(|d| url.contains(d))
}
```

## Key Concepts

### Privacy by Default

Compass enables privacy protections by default:
- Fingerprint resistance (canvas, WebGL, audio spoofing)
- Third-party cookie blocking
- Tracker blocking
- HTTPS-only mode
- Do Not Track / Global Privacy Control headers

### Per-transport hard off

The user can turn individual transports off.

When **TCP is off**, Compass must not use TCP for:
- HTTP and HTTPS page loads
- DNS over TCP
- DNS over HTTPS (HTTPS rides on TCP)
- WebRTC candidates that use TCP
- Any other engine path that would open TCP

When **UDP is off**, Compass must not use UDP for:
- DNS over UDP
- WebRTC
- QUIC / HTTP/3
- Any other engine path that would open UDP

A failed Tor attempt, a missing connector, or a page request is not a reason to open a disabled transport.

### Tor and Corsair

Tor is optional routing. It is not a substitute for the TCP and UDP switches.

Until Arti can be embedded safely in Rigging, Compass uses the Corsair process:

```
┌─────────────────┐     IPC      ┌─────────────────┐
│     Compass     │◄────────────►│     Corsair     │
│  (via Rigging)  │  Unix Socket │   (with Arti)   │
└─────────────────┘              └─────────────────┘
```

When Arti can be embedded safely in Rigging, Corsair is no longer needed as its own process. Do not document the separate process as permanent. Do not embed Arti in Compass today.

### Extended URL form

Rigging extends URL syntax so the transport is explicit:

```
http::tcp//example.com/
https::tor//check.torproject.org/
http::unix///tmp/app.sock/
http://example.onion/          # .onion selects Tor
```

Compass applies the user's transport switches to these URLs. An explicit transport that the user turned off fails.

### Transport routing (current crate vs product)

The current `TransportManager` still switches `Direct` and `Tor`, and can start Corsair. That is crate status. Product work replaces "mode" with per-transport policy and then enforces that policy in Rigging and Servo.

## Development Tasks

### Adding a Privacy Feature

1. Add configuration option to `PrivacyConfig` in `config.rs`
2. Implement protection logic in `privacy.rs`
3. Wire into browser at appropriate hook point
4. Add UI control
5. Write tests
6. Update documentation

### Integrating with Rigging

Compass uses Rigging for hosting and transports. Key integration points:
- `BrowserBuilder` / `BrowserConfig` / `BrowserEvent`
- Extended URL form and transport selection
- Hard-off enforcement for disabled transports, including DNS, WebRTC, and QUIC
- Cookie storage (isolation)
- Rendering (fingerprint spoofing)
- User agent (normalization)

The Servo fork integration branch is `develop` at `4b87d3a` (Servo 0.9.0). Rigging does not build that pin yet.

### Modifying Transport Behavior

1. Add per-transport on/off state (the current Direct/Tor enum is not the product)
2. Enforce hard off for DNS, WebRTC, QUIC, and HTTP on a disabled transport
3. Coordinate with Rigging
4. Test TCP off, UDP off, and Tor on or off
5. Keep Corsair as the interim Tor process only

## Common Commands

```bash
# Build
cargo build --release

# Run tests
cargo test

# Current CLI: load config and print privacy defaults
compass
compass --config ~/.config/compass/config.toml
```

`compass --tor` and browsing commands wait on Rigging embedding.

## Configuration

### Default Config Location
```
~/.config/compass/config.toml
```

### Configuration File

Current crate config:

```toml
[privacy]
fingerprint_resistance = true
block_third_party_cookies = true
clear_cookies_on_exit = false
clear_history_on_exit = false
do_not_track = true
block_trackers = true
https_only = true

[tor]
enabled = false
corsair_socket = "/tmp/corsair.sock"
auto_start_corsair = true
new_identity_per_tab = false

[window]
width = 1280
height = 800
maximized = false
show_toolbar = true

[network]
default_transport = "tcp"
timeout = 30
dns_over_https = true
doh_server = "https://cloudflare-dns.com/dns-query"
```

Product config still needs explicit TCP and UDP (and other transport) switches. `default_transport = "tcp"` or `"tor"` is the current crate shape, not the finished policy.

DNS over HTTPS uses TCP. If TCP is off, DoH must not run.

## Privacy Features Reference

### Fingerprint Resistance

| Feature | Effect |
|---------|--------|
| Canvas spoofing | Returns noise for canvas reads |
| WebGL spoofing | Normalizes WebGL fingerprint |
| Audio spoofing | Adds noise to AudioContext |
| User agent | Normalized to common browser |
| Timezone | Reports UTC |
| Language | Reports en-US |
| Screen size | Reports common resolution |

### Tracking Protection

- Blocklist of known tracker domains
- Third-party cookie blocking
- Referrer trimming
- DNT and GPC headers

## Important Notes

1. **Hard off**: TCP or UDP turned off stays off, including DNS, WebRTC, and QUIC
2. **Corsair is temporary**: Use the process until Arti can be embedded safely in Rigging
3. **Privacy Defaults**: Always default to more privacy
4. **User Choice**: Allow disabling protections and transports
5. **Performance**: Privacy features should not significantly impact speed
6. **Testing**: Test with TCP off, with UDP off, and with Tor on and off
7. **Servo pin**: Fork integration branch is `develop` at `4b87d3a`, Servo 0.9.0

## Error Handling

```rust
#[derive(Debug, Error)]
pub enum CompassError {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Transport error: {0}")]
    Transport(#[from] TransportError),

    #[error("Privacy error: {0}")]
    Privacy(String),

    #[error("Servo error: {0}")]
    Servo(String),
}
```

## Integration Testing

### Current CLI
```bash
compass
# Fingerprint resistance: on
# Tracker blocking: on
# HTTPS-only: on
```

### With Corsair (after embedding)
```bash
# Corsair's current CLI takes a positional socket path
corsair /tmp/servo-sockets/corsair.sock &
```

Compass still starts Corsair with `--socket` and default `/tmp/corsair.sock`. Align those before treating Tor process start as matching the daemon.

### Privacy Testing
```bash
# Test fingerprinting resistance
compass https://browserleaks.com/canvas

# Test tracker blocking
compass https://example.com
```

Those browsing commands wait on Rigging embedding. When they exist, also test that TCP off blocks HTTPS, DoH, and TCP WebRTC, and that UDP off blocks UDP DNS, WebRTC, and QUIC.

## Security Considerations

1. **Process Isolation**: Corsair runs as a separate process only until Arti can be embedded safely in Rigging
2. **Hard-off transports**: A disabled transport stays unused
3. **Minimal Permissions**: Browser runs with user privileges
4. **No Logging Sensitive Data**: URLs, cookies not logged
5. **Secure Defaults**: All privacy features on by default

## Using Rigging's API

Rigging currently exports `BrowserBuilder`, `BrowserConfig`, and `BrowserEvent` (also under `rigging::embed`). Integrate that API. Teach only names the Rigging crate exports.

```rust
use rigging::{BrowserBuilder, BrowserConfig, BrowserEvent};

let config = BrowserConfig::new("https://example.com/")
    .with_title("Compass")
    .with_size(1280, 800);

BrowserBuilder::new()
    .config(config)
    .on_event(|event| {
        match event {
            BrowserEvent::TitleChanged { title } => {
                // Update window title / tab title
            }
            BrowserEvent::Navigation(nav) => {
                // Update URL bar from navigation events
                let _ = nav;
            }
            _ => {}
        }
    })
    .run()?;
```

`BrowserBuilder::run` starts the window and event loop. Compass is not calling this yet. Harbor already launches `BrowserBuilder`.

Rigging also exports `Transport` and `TransportUrl` for the extended URL form. Compass should apply the user's transport switches on top of that form.

Headed Rigging embedding currently injects `UnixConnector` only. Compass browsing needs TCP and, when Tor is on, Tor, and it needs hard-off enforcement. `UnixConnector` is Harbor's local path.

## Common Mistakes to Avoid

**READ THIS SECTION CAREFULLY.** These are mistakes AI assistants keep making:

### 1. DO NOT Embed Servo Directly

**WRONG:**
```rust
use servo::Servo;
```

**RIGHT:**
```rust
use rigging::{BrowserBuilder, BrowserConfig};
```

**WHY:** Compass hosts Servo through Rigging. Rigging currently exports `BrowserBuilder`. Servo 0.9.0 on the fork also has its own embed types; Compass still goes through Rigging so Harbor and Compass share extended transports and the extended URL form.

### 2. DO NOT Modify Rigging for Compass-Specific Features

**WRONG:**
- Adding browser chrome to Rigging
- Putting Compass transport-switch UI into Rigging

**RIGHT:**
- Keep chrome and Compass policy in Compass
- Ask Rigging for transport hosting and the extended URL form

**WHY:** Rigging is shared with Harbor. Compass-specific code stays in Compass.

### 3. DO NOT Treat Harbor's Local-Only Path as Compass Browsing

**WRONG:**
```rust
let config = BrowserConfig::new("https://example.com/").unix_only();
```

**RIGHT:**
- Compass leaves internet transports available unless the user turns them off
- Harbor uses transports that are not TCP, UDP, or IP

**WHY:** Compass is a web browser. Harbor is a local app runner. `unix_only()` is a Harbor restriction, and Rigging does not enforce it yet.

### 4. DO NOT Treat Corsair as Permanent, and DO NOT Embed Arti in Compass

**WRONG:**
```rust
use arti_client::TorClient;
```

**RIGHT:**
```rust
// Interim: Tor through the Corsair process, reached via Rigging
// Later: Arti embedded safely in Rigging, and Corsair retired
```

**WHY:** Corsair exists because Arti has not been shown safe to embed with this Servo/Rigging stack. The product rule is that the separate process lasts only until that embedding is safe. Compass itself still should not pull Arti in.

### 5. DO NOT Forget Privacy Defaults

**WRONG:**
```rust
impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            fingerprint_resistance: false,  // Off by default
            // ...
        }
    }
}
```

**RIGHT:**
```rust
impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            fingerprint_resistance: true,   // On by default
            block_third_party_cookies: true,
            https_only: true,
            // ...
        }
    }
}
```

**WHY:** This is a privacy browser. Privacy features should be ON by default.

### 6. DO NOT Log Sensitive Data

**WRONG:**
```rust
log::info!("Navigating to: {}", url);
log::debug!("Cookie: {}", cookie_value);
```

**RIGHT:**
```rust
log::info!("Navigation started");
// Never log URLs, cookies, or form data
```

**WHY:** Privacy browser. Logs could leak user activity.

### 7. DO NOT Implement Transport Policy as Only Direct vs Tor

**WRONG:**
```rust
pub enum TransportMode {
    Direct,  // Standard TCP
    Tor,     // Via Corsair daemon
}
```

**RIGHT:**
```rust
// Each transport has its own switch. TCP off and UDP off are hard off,
// including DNS, WebRTC, and QUIC.
```

**WHY:** The user must be able to turn individual transports off. A Direct/Tor switch leaves UDP, DNS, WebRTC, and QUIC uncontrolled.

### 8. DO NOT Teach Rigging Names the Crate Does Not Export

Use `BrowserBuilder`, `BrowserConfig`, `BrowserEvent`, `Transport`, and `TransportUrl`. Check `rigging` `src/lib.rs` before documenting any other public type. Compass integrates `BrowserBuilder` unless Rigging later exports a replacement.

## Development Workflow: TDD and Commits

### Test-Driven Development

**Write tests BEFORE or ALONGSIDE implementation code.**

```rust
#[cfg(test)]
mod tests {
    #[test]
    fn test_privacy_defaults_are_strict() {
        let config = PrivacyConfig::default();
        assert!(config.fingerprint_resistance);
        assert!(config.block_third_party_cookies);
        assert!(config.https_only);
    }
}
```

### Commit Frequently

**Commit after every successful test run.**

```bash
cargo test && git add -A && git commit -m "feat: add fingerprint resistance"
```

## Knowledge Management Strategy

This project uses a **four-tier content organization system** (same as llmfp, klareco, pdfe, harbor, rigging):

| Content Type | Where It Goes | Why |
|--------------|---------------|-----|
| **Concepts, algorithms, theory** | [Wiki](https://github.com/marctjones/compass/wiki) | Educational, timeless reference |
| **Research, ideas, lab notes** | [Discussions](https://github.com/marctjones/compass/discussions) | Unstructured exploration, feedback |
| **Bugs, features, tasks** | [Issues](https://github.com/marctjones/compass/issues) | Actionable items with completion criteria |
| **Code documentation, setup** | Markdown files | Version-controlled, code-specific |

### Key Rules

1. **DO NOT create markdown files for educational content** - Use the Wiki
2. **DO NOT add TODO comments in code** - Create GitHub issues instead
3. **DO reference issue numbers** in commits: `Fixes #17` or `See issue #25`
4. **DO create issues proactively** when discovering bugs or enhancements

### GitHub CLI Commands

```bash
# Issues
gh issue list                              # List open issues
gh issue create --title "X" --label "bug"  # Create issue
gh issue close 123 --comment "Fixed"       # Close with comment

# Wiki (separate git repo)
git clone https://github.com/marctjones/compass.wiki.git
# Edit .md files, then: git add . && git commit -m "msg" && git push
```

## Related Projects

- [Rigging](https://github.com/marctjones/rigging) - Extended transports and extended URL form; hosts Servo
- [Corsair](https://github.com/marctjones/corsair) - Interim Tor process until Arti embeds in Rigging
- [Harbor](https://github.com/marctjones/harbor) - Local apps with no TCP, UDP, or IP
- [marctjones/servo](https://github.com/marctjones/servo) - Fork; `develop` at `4b87d3a`, Servo 0.9.0
- [Servo](https://github.com/servo/servo) - Browser engine (via Rigging)
- [Tor Browser](https://www.torproject.org/) - Reference for privacy features
