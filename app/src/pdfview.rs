//! PDF tabs on macOS and Linux: Mozilla's pdf.js viewer (page list, zoom, search, rotate, highlight,
//! draw, text, signatures, save) served from inside the app, instead of the engine's bare PDF view.
//! Windows keeps Edge's own PDF viewer, which already has these tools.
#[cfg(not(windows))]
use include_dir::{include_dir, Dir};
#[cfg(not(windows))]
use std::borrow::Cow;
#[cfg(not(windows))]
use std::path::PathBuf;
#[cfg(not(windows))]
use wry::http::{header::CONTENT_TYPE, Request, Response};

#[cfg(not(windows))]
static PDFJS: Dir = include_dir!("$CARGO_MANIFEST_DIR/assets/pdfjs");
#[cfg(not(windows))]
pub const SCHEME: &str = "wppdf";
const VIEWER: &str = "wppdf://localhost/web/viewer.html?file=";
const FILE: &str = "wppdf://localhost/file";

#[cfg(not(windows))]
/// The viewer's address for a local PDF tab (`file:///…pdf`), or None for any other page.
pub fn viewer_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok().filter(|u| u.scheme() == "file" && u.path().to_ascii_lowercase().ends_with(".pdf"))?;
    let file = format!("{FILE}{}", u.path());
    Some(format!("{VIEWER}{}", url::form_urlencoded::byte_serialize(file.as_bytes()).collect::<String>()))
}

/// Back from the viewer's address to the file's, so the tab keeps (and saves) `file:///…pdf`.
pub fn file_url(url: &str) -> Option<String> {
    let q = url.strip_prefix(VIEWER)?;
    let file: String = url::form_urlencoded::parse(format!("f={q}").as_bytes()).next()?.1.into_owned();
    Some(format!("file://{}", file.strip_prefix(FILE)?))
}

#[cfg(not(windows))]
pub fn handle(req: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = req.uri().path();
    let found: Option<(Cow<'static, [u8]>, &str)> = if let Some(p) = path.strip_prefix("/file") {
        // Only PDFs, read when asked: a tab's own document.
        url::Url::parse(&format!("file://{p}")).ok().and_then(|u| u.to_file_path().ok())
            .filter(|f: &PathBuf| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")))
            .and_then(|f| std::fs::read(f).ok())
            .map(|b| (Cow::Owned(b), "application/pdf"))
    } else {
        PDFJS.get_file(path.trim_start_matches('/')).map(|f| (Cow::Borrowed(f.contents()), mime(path)))
    };
    match found {
        Some((body, ty)) => Response::builder().header(CONTENT_TYPE, ty).body(body),
        None => Response::builder().status(404).body(Cow::Borrowed(&b""[..])),
    }
    .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..])))
}

#[cfg(not(windows))]
fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html",
        "mjs" | "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "gif" => "image/gif",
        "wasm" => "application/wasm",
        "ftl" | "json" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    #[test]
    fn viewer_and_file_urls_round_trip() {
        let f = "file:///Users/ed/Downloads/My%20Quote%20(v7).pdf";
        let v = viewer_url(f).unwrap();
        assert!(v.starts_with(VIEWER));
        assert_eq!(file_url(&v).as_deref(), Some(f));
        assert!(viewer_url("https://x.com/a.pdf").is_none());
        assert!(viewer_url("file:///a.txt").is_none());
        assert!(PDFJS.get_file("web/viewer.html").is_some());
    }
}
