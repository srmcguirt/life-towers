//! Asking public web services for data. They only learn which part of which data is wanted, never
//! who asks.

use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use bytes::Bytes;
use serde_json::Value;

pub(crate) fn agent() -> ureq::Agent {
    waiting(90)
}

/// One that soon gives up, to try out services that may not answer.
pub(crate) fn hasty() -> ureq::Agent {
    waiting(12)
}

fn waiting(seconds: u64) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder().tls_config(tls).user_agent("life-towers-game/0.1").timeout_connect(Some(Duration::from_secs(10))).timeout_recv_response(Some(Duration::from_secs(25))).timeout_global(Some(Duration::from_secs(seconds))).build().into()
}

/// How many seconds to wait before each time that something is tried.
const PATIENT: &[u64] = &[0, 1, 3];

/// Try something until it works. The answer says if trying again can help.
fn patiently<T>(url: &str, waits: &[u64], mut ask: impl FnMut() -> Result<T, (String, bool)>) -> Result<T, String> {
    let mut last = String::new();
    for &wait in waits {
        std::thread::sleep(Duration::from_secs(wait));
        match ask() {
            Ok(got) => return Ok(got),
            Err((why, false)) => return Err(format!("{url}: {why}")),
            Err((why, true)) => last = why,
        }
    }
    Err(format!("{url}: {last}"))
}

fn body(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Bytes, (String, bool)> {
    match r {
        Ok(mut r) => r.body_mut().with_config().limit(200 << 20).read_to_vec().map(Bytes::from).map_err(|e| (e.to_string(), true)),
        Err(ureq::Error::StatusCode(code)) => Err((code.to_string(), code >= 500)),
        Err(e) => Err((e.to_string(), true)),
    }
}

/// A file, or the part of it from one byte to another.
pub(crate) fn get(web: &ureq::Agent, url: &str, part: Option<(u64, u64)>) -> Result<Bytes, String> {
    patiently(url, PATIENT, || {
        let mut ask = web.get(url);
        if let Some((from, to)) = part {
            ask = ask.header("Range", format!("bytes={from}-{}", to - 1));
        }
        match ask.call() {
            // Without this a server that ignores the question would send a gigabyte.
            Ok(r) if part.is_some() && r.status() != 206 => Err(("cannot be read in parts".into(), false)),
            r => body(r),
        }
    })
}

pub(crate) fn json(web: &ureq::Agent, url: &str) -> Result<Value, String> {
    serde_json::from_slice(&get(web, url, None)?).map_err(|e| format!("{url}: {e}"))
}

/// Is there a file at this address, and how large is it?
pub(crate) fn size(web: &ureq::Agent, url: &str) -> Result<u64, String> {
    let r = web.head(url).call().map_err(|e| format!("{url}: {e}"))?;
    r.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).ok_or_else(|| format!("{url}: a file without a size"))
}

/// Ask a map service a question. Such services report their own trouble in an ordinary answer.
pub(crate) fn ask(web: &ureq::Agent, url: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    ask_after(web, url, form, PATIENT)
}

/// The same for a service that may not be there: it gets one chance.
pub(crate) fn ask_once(web: &ureq::Agent, url: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    ask_after(web, url, form, &[0])
}

fn ask_after(web: &ureq::Agent, url: &str, form: &[(&str, &str)], waits: &[u64]) -> Result<Value, String> {
    patiently(url, waits, || {
        let got: Value = serde_json::from_slice(&body(web.post(url).send_form(form.iter().copied()))?).map_err(|e| (e.to_string(), true))?;
        match got.get("error") {
            Some(e) => Err((e.to_string(), e["code"].as_u64().is_some_and(|c| c >= 500))),
            None => Ok(got),
        }
    })
}

/// The lines of a packed text file.
pub(crate) fn lines(gz: &[u8]) -> impl Iterator<Item = String> + '_ {
    BufReader::new(flate2::read::MultiGzDecoder::new(gz)).lines().map_while(Result::ok)
}

/// The first file in a zip archive.
pub(crate) fn unzip(zip: &[u8]) -> Option<Vec<u8>> {
    let two = |at: usize| Some(u16::from_le_bytes(zip.get(at..at + 2)?.try_into().ok()?) as usize);
    if zip.get(..4)? != b"PK\x03\x04" {
        return None;
    }
    let from = 30 + two(26)? + two(28)?;
    let mut out = Vec::new();
    match two(8)? {
        8 => drop(flate2::read::DeflateDecoder::new(zip.get(from..)?).read_to_end(&mut out).ok()?),
        _ => return None,
    }
    Some(out)
}

/// Do the same to many things, a few at a time, and keep their order.
pub(crate) fn several<T: Sync, R: Send>(all: &[T], at_once: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::with_capacity(all.len()));
    std::thread::scope(|s| {
        for _ in 0..at_once.min(all.len()) {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(one) = all.get(k) else { break };
                    let got = work(one);
                    done.lock().unwrap().push((k, got));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}
