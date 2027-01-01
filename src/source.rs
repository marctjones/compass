/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! View-source and link-hover chrome. Compass asks Rigging; it does not parse
//! transports or rewrite the page URL.

use rigging::{DataRequest, ParsedUrl, Policy, RiggingNetwork};

/// Chrome display spelling for a hovered href, including the egress a click would use.
pub fn hover_chrome(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    if let Ok(link) = rigging::resolve_link(base, href) {
        return Some(link.chrome_url);
    }
    chrome_for_href(href)
}

/// Chrome spelling for an absolute href when a join against the page is unavailable.
pub fn chrome_for_href(href: &str) -> Option<String> {
    let parsed = ParsedUrl::parse(href).ok()?;
    if let Some(egress) = parsed.egress.as_deref() {
        return Some(parsed.chrome_display(egress));
    }
    let policy = rigging::current_policy().unwrap_or_else(Policy::compass);
    let egress = rigging::select_egress(&parsed, &policy).ok()?;
    Some(parsed.chrome_display(&egress))
}

/// Fetch the document named by `chrome_url` and return that URL plus the response body.
pub fn fetch_view_source(chrome_url: &str) -> Result<(String, String), String> {
    let chrome_url = chrome_url.trim();
    let chrome_url = if chrome_url.is_empty() {
        rigging::committed_load()
            .map(|report| report.chrome_url)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| "no document is loaded".to_string())?
    } else {
        chrome_url.to_string()
    };
    let body = fetch_body(&chrome_url)?;
    Ok((chrome_url, body))
}

fn fetch_body(url: &str) -> Result<String, String> {
    let parsed = ParsedUrl::parse(url).map_err(|error| error.to_string())?;
    let policy = rigging::current_policy().unwrap_or_else(Policy::compass);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async move {
        let network = RiggingNetwork::new(policy);
        let request = DataRequest {
            url: parsed.serialize(),
            parsed_url: parsed,
            method: "GET".into(),
            headers: Vec::new(),
            body: Vec::new(),
        };
        let response = network
            .fetch(request)
            .await
            .map_err(|error| error.to_string())?;
        Ok(String::from_utf8_lossy(&response.body).into_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_display_writes_the_mapped_tor_egress() {
        let parsed = ParsedUrl::parse("https://example.com/").unwrap();
        assert_eq!(parsed.serialize(), "https://example.com/");
        assert_eq!(parsed.chrome_display("tor"), "https::tor//example.com/");
        assert_eq!(parsed.chrome_display("tcp"), "https::tcp//example.com/");
    }

    #[test]
    fn pinned_href_keeps_tor_in_chrome() {
        let parsed = ParsedUrl::parse("https::tor//example.com/").unwrap();
        assert_eq!(
            chrome_for_href("https::tor//example.com/").as_deref(),
            Some("https::tor//example.com/")
        );
        assert_eq!(parsed.serialize_standard(), "https://example.com/");
    }

    #[test]
    fn file_chrome_stays_a_file_url() {
        let parsed = ParsedUrl::parse("file:///tmp/page-a.html").unwrap();
        assert_eq!(parsed.chrome_display("file"), "file:///tmp/page-a.html");
    }

    #[test]
    fn mapped_https_hover_writes_the_tor_egress() {
        assert_eq!(
            chrome_for_href("https://example.com/").as_deref(),
            Some("https::tor//example.com/")
        );
        assert_eq!(
            hover_chrome("https://example.com/", "https://example.com/").as_deref(),
            Some("https::tor//example.com/")
        );
    }
}
