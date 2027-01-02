# Compass Implementation Plan

Updated 1 Jan 2027, America/New_York.

Compass is a privacy-focused web browser. The user can turn individual transports off. When TCP or UDP is off, that transport stays hard off, including DNS, WebRTC, and QUIC. A Direct/Tor switch is not the product. Tor is optional routing. Arti runs in Rigging. Corsair stays a separate repository until Marc decides. Do not delete it. Do not embed Arti in Compass.

Compass depends on Rigging only. Rigging hosts Servo, owns the parser, policy, HTTP, TLS, and egress, and asks the Servo fork for nothing except rendering, script, layout, CORS, the cookie jar, and redirect following. Compass does not depend on Servo.

## Current pins

| Tree | Commit |
| --- | --- |
| Compass `main` | `9e4839c` |
| Rigging pin in Compass | `d9fa334` |
| Webrender pin in Compass | `aed80bf` |
| Rigging `main` | `d9fa334`, Servo `aed80bf` |
| Servo fork `develop` | `aed80bf` |
| Harbor `main` | `acff58c`, Rigging `87c5679` |

Harbor is behind current Rigging. Bump that pin before treating Harbor as current.

## Architecture review, 31 Dec 2026

Keep the request-hook split. Servo asks. Rigging fetches. Do not pull Fetch, CORS, or redirect following out of Servo. Do not put a dial hook under Servo's own HTTP client.

The remaining rewrite is leftover copies, not a new network seam:

- Rigging still hosts a copied servoshell. Host `servo::WebView` instead. Rigging #25.
- Rigging still speaks HTTP/1.1 by hand in `src/http_exchange.rs`. Use a library client on the stream Rigging opened, including HTTP/2. Rigging #26.
- Rigging still compiles connector modules and `TransportUrl`. Delete that second parser and the connector boundary. Rigging #27.
- The Servo fork still builds `components/net/transport_url.rs`, which splits Unix paths, rewrites localhost, and downgrades HTTPS. Delete it. Rigging #28.
- Cookies and the HTTP cache are still keyed by origin. Partition them by the egress Rigging used. Servo still attaches cookies and follows redirects. Rigging #29.

Upstream Servo `WebViewDelegate::load_web_resource` and `NetworkManager` are not enough for hard-off. The fork still has to ask Rigging for every resource.

## Current status

The window on this landing:

- `compass` opens a headed window on the DuckDuckGo homepage, with Back, Forward, Reload, Stop, tabs, a URL bar, a TCP switch, sticky host, view-source, and a readout of which transports are on or off. With TCP off, that homepage is DuckDuckGo's onion and the load uses Tor. A new tab opens the same homepage. Address-bar text that is not a URL searches DuckDuckGo HTML results. The wheel scrolls the page. Alert, confirm, prompt, and select dropdowns show in the window.
- Go lists recent visits. History and cookies stay on this machine across launches unless a privacy setting clears them.
- A document the engine would not render opens a save dialog. The download uses the egress already chosen for that load.
- Go and the policy inspector can request a new identity. The status line shows Tor readiness, identity, and the isolation id Rigging assigned to each site.
- Default privacy settings apply a normalized user agent, fingerprint resistance, and third-party cookie blocking on live loads.
- The address bar, link hover, and view-source show the egress actually used
- Sticky host starts on. A host stays on the egress first used for that host
- TCP starts off. Ordinary HTTP and HTTPS leave through Tor. `.onion` stays on Tor when TCP is on
- `--tcp` starts with TCP on. `--closed` turns TCP and Tor off. `--sticky-off` starts with sticky host off
- `--status` prints privacy defaults
- UDP and WebRTC stay off
- Compass depends on Rigging and does not start Corsair for the page load
- `--webdriver-socket` asks Rigging to serve WebDriver HTTP on that Unix path. `compass-webdriver-bridge` listens on the runner port and forwards to that socket. Ordinary defaults stay unchanged.
- Rigging honors the runner `HOST_FILE`, so `web-platform.test` resolves with no DNS query. One HTTP testharness file can load with TCP on and the other egresses off for that process.
- The WebDriver bridge can put a Unix HTTP front in front of local wptserve. Every stock navigate on a keep-alive WebDriver connection is rewritten onto that Unix URL, including HTTPS and HTTP/2 navigates, keeping the test host and the real port. Page scripts see the standard HTTP URL. The stored URL and Compass chrome keep the socket path.
- A process can turn pipe on and leave TCP, Tor, Unix, file, UDP, and WebRTC off. Pipe stays off by default. The bridge pipe HTTP front is a named pipe. Every stock navigate on a keep-alive connection is rewritten onto that pipe URL, including HTTPS and HTTP/2 navigates, keeping the test host and the real port. The front forwards to the Host port. Page scripts see the standard HTTP URL. The stored URL and Compass chrome keep the pipe pin.

Still open on Compass:

- Remove leftover `src/transport.rs` Direct/Tor mode and Corsair process start. The window policy does not use that module
- Privacy chrome beyond the TCP switch: tracker list and bookmarks
- Cookie isolation by egress waits on Rigging #29

## What Compass uses from Servo

Through Rigging:

| Component | Role |
| --- | --- |
| WebRender, Stylo, Layout, Script | Paint, CSS, layout, JavaScript |
| Request hook | Servo asks Rigging for each hop, file read, and directory listing |
| Cookie jar, CORS, redirects | Stay in Servo. Storage must be partitioned by egress |

Compass does not use servoshell chrome. The toolbar, tabs, and bookmarks stay in Compass.

## Transport rules

- TCP off refuses TCP HTTP and HTTPS, TCP DNS, DNS over HTTPS, and TCP WebRTC
- UDP off refuses UDP DNS, WebRTC, and QUIC
- A disabled transport is not a fallback
- Ordinary `http` and `https` use Tor while TCP is off
- `https::tor`, `https+tor`, and `tor://` stay on Tor when TCP is on
- An explicit transport that is off fails
- File and Unix stay available under Compass defaults. Pipe stays off by default. Harbor does not use those Compass defaults

## Remaining Compass work

### Pin and leftovers

- [x] Depend on Rigging `d9fa334`, with the Webrender pin that tree requires
- [ ] Delete Direct/Tor `TransportManager` and Corsair supervision from the Compass crate
- [ ] Drop the unused `default_transport` config once nothing reads it

### Privacy and chrome

- [ ] Pass the tracker filter into Rigging. The current blocklist is a small hardcoded set
- [x] Apply fingerprint resistance in the engine. The settings object alone does not change a page
- [ ] Tabs, bookmarks, settings, and privacy indicators
- [x] New identity and circuit display on the Rigging Tor plugin, not a new Corsair protocol
- [ ] Cookie and cache isolation by egress, after Rigging #29

### Not Compass work

Hosting `servo::WebView`, the HTTP library client, parser deletion, and connector deletion belong in Rigging and the Servo fork. Compass waits on those only as a Rigging dependency.

## Milestones

- Compass crate can build. Done on GitHub `main`: the crate declares Rigging and ships a binary. Compass #10 can close.
- Compass Tor-default browser. The MVP window landed. Remaining: pin current Rigging, remove Direct/Tor leftovers, cookie partition after Rigging.
- Compass privacy and chrome. The TCP switch, egress in the address bar and hover, sticky host, view-source, and the transport readout are in the window. Tabs, bookmarks, and tracker UI are still open.
- Tor plugin. Product UI only. Arti already lives in Rigging. Corsair issues stay on hold.
- Hard-off transports. TCP off and UDP off are enforced by Rigging policy. Egress-partitioned cookies and cache are still open.

## Checks

- Compass default paints `https://example.com/` over Tor and makes no TCP connection
- TCP on paints the same clearnet URL over TCP. `.onion` stays on Tor
- TCP and Tor both off makes an ordinary public page fail
- After the pin bump, repeat those checks on the new Rigging revision
- WebDriver driver slice: with Compass `--closed`, `GET /status` on the bridge port succeeds, a session starts, `about:blank` navigates, and `execute_script` returns a page value.
- TCP page run: with `HOST_FILE` set, TCP on, and Tor, Unix, file, pipe, UDP, and WebRTC off for that process, the bridge loads `/testharness_runner.html` and one HTTP testharness file from `http://web-platform.test`. The committed document egress is TCP.
- Unix page run: with Unix on and TCP, Tor, file, pipe, UDP, and WebRTC off for that process, the bridge Unix front loads `/testharness_runner.html` and one HTTP testharness file. The committed document egress is Unix. Compass opens no TCP. `location.href` is `http://web-platform.test:8000/js/builtins/Math.max.html`.
- Pipe page run: with pipe on and TCP, Tor, Unix, file, UDP, and WebRTC off for that process, the bridge named-pipe front loads `/testharness_runner.html` and one HTTP testharness file. The committed document egress is pipe. Compass opens no TCP. `location.href` is `http://web-platform.test:8000/js/builtins/Math.max.html`. The front is a FIFO (`prw-`, `lsof` TYPE `FIFO`).

## Contributing

See AGENTS.md.
