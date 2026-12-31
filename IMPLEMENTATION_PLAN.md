# Compass Implementation Plan

Updated 31 Dec 2026, America/New_York.

Compass is a privacy-focused web browser. The user can turn individual transports off. When TCP or UDP is off, that transport stays hard off, including DNS, WebRTC, and QUIC. A Direct/Tor switch is not the product. Tor is optional routing. Arti runs in Rigging. Corsair stays a separate repository until Marc decides. Do not delete it. Do not embed Arti in Compass.

Compass depends on Rigging only. Rigging hosts Servo, owns the parser, policy, HTTP, TLS, and egress, and asks the Servo fork for nothing except rendering, script, layout, CORS, the cookie jar, and redirect following. Compass does not depend on Servo.

## Current pins

| Tree | Commit |
| --- | --- |
| Compass `main` | `840cb1f` |
| Rigging pin in Compass | `ee880af` |
| Webrender pin in Compass | `5d6e64e` |
| Rigging `main` | `700dff8`, Servo `acbcc0c3` |
| Servo fork `develop` | `acbcc0c3` |
| Harbor `main` | `acff58c`, Rigging `87c5679` |

Compass and Harbor are behind current Rigging. Bump those pins before treating the products as current.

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

The MVP window works on Compass `main` at `840cb1f`:

- `compass` opens a headed window with Back, Reload, a URL bar, and a TCP switch
- TCP starts off. Ordinary HTTP and HTTPS leave through Tor. `.onion` stays on Tor when TCP is on
- `--tcp` starts with TCP on. `--closed` turns TCP and Tor off
- `--status` prints privacy defaults
- UDP and WebRTC stay off
- Compass depends on Rigging and does not start Corsair for the page load

Still open on Compass:

- Pin current Rigging `700dff8` and the matching Webrender revision. Compass #12
- Remove leftover `src/transport.rs` Direct/Tor mode and Corsair process start. The window policy does not use that module
- Privacy chrome beyond the TCP switch: tracker list, fingerprint resistance applied in the engine, tabs, bookmarks, Tor identity UI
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
- File, Unix, and pipe stay available under Compass defaults. Harbor does not use those Compass defaults

## Remaining Compass work

### Pin and leftovers

- [ ] Depend on Rigging `700dff8` or later, with the Webrender pin that tree requires
- [ ] Delete Direct/Tor `TransportManager` and Corsair supervision from the Compass crate
- [ ] Drop the unused `default_transport` config once nothing reads it

### Privacy and chrome

- [ ] Pass the tracker filter into Rigging. The current blocklist is a small hardcoded set
- [ ] Apply fingerprint resistance in the engine. The settings object alone does not change a page
- [ ] Tabs, bookmarks, settings, and privacy indicators
- [ ] New identity and circuit display on the Rigging Tor plugin, not a new Corsair protocol
- [ ] Cookie and cache isolation by egress, after Rigging #29

### Not Compass work

Hosting `servo::WebView`, the HTTP library client, parser deletion, and connector deletion belong in Rigging and the Servo fork. Compass waits on those only as a Rigging dependency.

## Milestones

- Compass crate can build. Done on GitHub `main`: the crate declares Rigging and ships a binary. Compass #10 can close.
- Compass Tor-default browser. The MVP window landed. Remaining: pin current Rigging, remove Direct/Tor leftovers, cookie partition after Rigging.
- Compass privacy and chrome. Not started beyond the TCP switch and the URL bar.
- Tor plugin. Product UI only. Arti already lives in Rigging. Corsair issues stay on hold.
- Hard-off transports. TCP off and UDP off are enforced by Rigging policy. Egress-partitioned cookies and cache are still open.

## Checks

- Compass default paints `https://example.com/` over Tor and makes no TCP connection
- TCP on paints the same clearnet URL over TCP. `.onion` stays on Tor
- TCP and Tor both off makes an ordinary public page fail
- After the pin bump, repeat those checks on the new Rigging revision

## Contributing

See AGENTS.md.
