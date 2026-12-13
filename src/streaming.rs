//! Ranged, on-demand MP4 byte source for progressive playback.
//!
//! The old path downloaded the whole file before any sound (30–60 s on
//! mobile data). YouTube's MP4s are not fast-start: the `moov` metadata
//! usually sits at the end, so a decoder needs random access. This source
//! fetches 256 KB ranges on demand (first the header, then the tail for
//! `moov`, then sequential media ranges as playback proceeds) and caches
//! them — the same shape as upstream's `stream.rs` StreamReader, reduced
//! to blocking range fetches on the decoder's own thread.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use reqwest::blocking::Client;

const CHUNK: u64 = 256 * 1024; // smaller ranges = faster first sound on slow links

struct Inner {
    url: String,
    total: u64,
    cache: BTreeMap<u64, Vec<u8>>, // chunk-start -> bytes (<= CHUNK, last may be short)
}

pub struct RangedSource {
    inner: std::sync::Mutex<Inner>,
    pos: u64,
    client: Client,
}

fn fetch_range(client: &Client, inner: &mut Inner, start: u64) -> io::Result<()> {
    if start >= inner.total {
        return Ok(());
    }
    let end = (start + CHUNK).min(inner.total);
    if let Some(bytes) = inner.cache.get(&start) {
        if (bytes.len() as u64) >= end - start {
            return Ok(());
        }
    }
    let range = format!("bytes={start}-{}", end - 1);
    let resp = client.get(&inner.url)
        .header("User-Agent", crate::core::UA)
        .header("Range", &range)
        .send()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    let status = resp.status().as_u16();
    if status != 206 && status != 200 {
        return Err(io::Error::new(io::ErrorKind::Other, format!("range fetch HTTP {status}")));
    }
    let body = resp.bytes().map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    if status == 200 && start != 0 {
        // Server ignored Range and sent the file from 0; keep the slice we need.
        if (body.len() as u64) > start {
            let hi = body.len().min((start + CHUNK) as usize);
            inner.cache.insert(start, body[start as usize..hi].to_vec());
        }
        return Ok(());
    }
    inner.cache.insert(start, body.to_vec());
    Ok(())
}

impl RangedSource {
    pub fn new(url: String, total: u64) -> Self {
        Self {
            inner: std::sync::Mutex::new(Inner { url, total, cache: BTreeMap::new() }),
            pos: 0,
            client: Client::builder().timeout(Duration::from_secs(30)).build().unwrap_or_default(),
        }
    }
}

impl Read for RangedSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut guard = self.inner.lock().unwrap();
        if self.pos >= guard.total {
            return Ok(0);
        }
        let chunk_start = self.pos / CHUNK * CHUNK;
        let have = guard.cache.range(..=chunk_start).next_back()
            .is_some_and(|(&cs, b)| cs + b.len() as u64 > self.pos);
        if !have {
            fetch_range(&self.client, &mut guard, chunk_start)?;
        }
        let (cs, bytes) = guard.cache.range(..=chunk_start).next_back()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "no data after fetch"))?;
        let avail = (cs + bytes.len() as u64 - self.pos) as usize;
        let n = avail.min(buf.len());
        let off = (self.pos - cs) as usize;
        buf[..n].copy_from_slice(&bytes[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for RangedSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let total = self.inner.lock().unwrap().total;
        let base = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => total as i128 + n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
        };
        if base < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.pos = (base as u64).min(total);
        Ok(self.pos)
    }
}

/// Build a rodio decoder over the ranged source; probes header + `moov`
/// (range fetches) so it returns ready to play. Call off the UI thread.
pub fn build_decoder(url: String, total: u64) -> Result<rodio::Decoder<RangedSource>, String> {
    let source = RangedSource::new(url, total);
    let mut builder = rodio::Decoder::builder().with_data(source);
    if total > 0 {
        builder = builder.with_byte_len(total);
    }
    builder.build().map_err(|e| format!("decoder: {e}"))
}
