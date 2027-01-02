/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! DuckDuckGo homepage and address-bar search. The load still follows policy.

use rigging::Policy;

/// Official DuckDuckGo onion service. Used when Tor is the egress.
pub const DUCKDUCKGO_ONION: &str =
    "https://duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion/";

/// Clearnet DuckDuckGo. Policy still sends this over Tor while TCP is off.
pub const DUCKDUCKGO_CLEARNET: &str = "https://duckduckgo.com/";

/// Homepage for a new window or a new tab.
pub fn homepage_url(policy: &Policy) -> String {
    duckduckgo_origin(policy).to_string()
}

/// Turn address-bar text into a navigation URL. A real URL stays a URL.
pub fn resolve_address_bar(input: &str, policy: &Policy) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() || looks_like_url(trimmed) {
        normalize_url(trimmed)
    } else {
        search_url(trimmed, policy)
    }
}

/// DuckDuckGo results for a query that is not a URL.
///
/// The HTML results page is used so a search still shows results when the
/// scripted results page does not paint.
pub fn search_url(query: &str, policy: &Policy) -> String {
    let encoded = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect::<String>();
    format!("{}html/?q={}", duckduckgo_origin(policy), encoded)
}

fn duckduckgo_origin(policy: &Policy) -> &'static str {
    if policy.tor && !policy.tcp {
        DUCKDUCKGO_ONION
    } else {
        DUCKDUCKGO_CLEARNET
    }
}

fn looks_like_url(input: &str) -> bool {
    if input.chars().any(char::is_whitespace) {
        return false;
    }
    if input.contains(':') {
        return true;
    }
    if input.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = input.split(['/', '?', '#']).next().unwrap_or(input);
    host.contains('.')
}

fn normalize_url(input: &str) -> String {
    if input.is_empty() || input.contains(':') {
        input.to_string()
    } else {
        format!("https://{input}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tcp_off() -> Policy {
        Policy::compass()
    }

    fn tcp_on() -> Policy {
        let mut policy = Policy::compass();
        policy.tcp = true;
        policy
    }

    #[test]
    fn homepage_uses_the_onion_when_tor_is_the_egress() {
        assert_eq!(homepage_url(&tcp_off()), DUCKDUCKGO_ONION);
    }

    #[test]
    fn homepage_uses_clearnet_when_tcp_is_on() {
        assert_eq!(homepage_url(&tcp_on()), DUCKDUCKGO_CLEARNET);
    }

    #[test]
    fn a_non_url_query_searches_duckduckgo() {
        assert_eq!(
            resolve_address_bar("privacy", &tcp_off()),
            format!("{DUCKDUCKGO_ONION}html/?q=privacy")
        );
        assert_eq!(
            resolve_address_bar("hello world", &tcp_off()),
            format!("{DUCKDUCKGO_ONION}html/?q=hello+world")
        );
        assert_eq!(
            resolve_address_bar("privacy", &tcp_on()),
            format!("{DUCKDUCKGO_CLEARNET}html/?q=privacy")
        );
    }

    #[test]
    fn a_real_url_is_not_treated_as_a_search() {
        assert_eq!(
            resolve_address_bar("https://example.com/", &tcp_off()),
            "https://example.com/"
        );
        assert_eq!(
            resolve_address_bar("example.com", &tcp_off()),
            "https://example.com"
        );
        assert_eq!(
            resolve_address_bar("https::tor//example.com/", &tcp_off()),
            "https::tor//example.com/"
        );
        assert_eq!(
            resolve_address_bar("file:///tmp/page-a.html", &tcp_off()),
            "file:///tmp/page-a.html"
        );
        assert_eq!(
            resolve_address_bar(DUCKDUCKGO_ONION, &tcp_off()),
            DUCKDUCKGO_ONION
        );
    }
}
