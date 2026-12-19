// IO KMZ. Entry .kml dibaca/ditulis; entry lain disalin apa adanya.
// Metadata (timestamp file zip, metode kompresi, external_attr) dipertahankan
// dari sumber — PY writestr(ZipInfo) menyalinnya persis; crate zip memaksa
// S_IFREG, jadi external_attr dirakit sendiri dari CD mentah (patch).

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;
use zip::{DateTime, ZipArchive, ZipWriter};

const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];

pub struct KmzEntry {
    pub name: String,
    pub is_kml: bool,
    pub modified: Option<DateTime>,
    pub method: CompressionMethod,
    pub unix_mode: Option<u32>,
    /// external_attr mentah dari CD input — ditulis ulang apa adanya
    /// (padanan `zf_out.writestr(item, …)` PY yg menyalin ZipInfo).
    pub ext_attr: u32,
    pub data: Vec<u8>,
}

/// Walk CD file zip → {nama entry → external_attr mentah}.
fn read_cd_ext_attrs(bytes: &[u8]) -> HashMap<String, u32> {
    let mut out = HashMap::new();
    let Some(eocd) = bytes.windows(4).rposition(|w| w == EOCD_SIG) else {
        return out;
    };
    if eocd + 22 > bytes.len() {
        return out;
    }
    let cd_off = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]) as usize;
    if cd_off >= bytes.len() {
        return out;
    }
    let mut pos = cd_off;
    while pos + 46 <= bytes.len() && bytes[pos..pos + 4] == CD_SIG {
        let want = u32::from_le_bytes([
            bytes[pos + 38],
            bytes[pos + 39],
            bytes[pos + 40],
            bytes[pos + 41],
        ]);
        let nlen = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let elen = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let clen = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        if pos + 46 + nlen <= bytes.len() {
            if let Ok(name) = std::str::from_utf8(&bytes[pos + 46..pos + 46 + nlen]) {
                out.insert(name.to_string(), want);
            }
        }
        pos += 46 + nlen + elen + clen;
    }
    out
}

pub fn read_all(path: &str) -> io::Result<Vec<KmzEntry>> {
    let raw = std::fs::read(path)?;
    let cd_attrs = read_cd_ext_attrs(&raw);
    let mut archive = ZipArchive::new(Cursor::new(&raw))?;
    let mut out = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        let is_kml = name.to_lowercase().ends_with(".kml");
        let modified = entry.last_modified();
        let method = entry.compression();
        let unix_mode = entry.unix_mode();
        let mut data = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut data)?;
        out.push(KmzEntry {
            ext_attr: *cd_attrs.get(&name).unwrap_or(&0),
            name,
            is_kml,
            modified,
            method,
            unix_mode,
            data,
        });
    }
    Ok(out)
}

/// Timpa external_attr di CD output dengan nilai input (crate memaksa
/// S_IFREG; PY menyalin ZipInfo apa adanya). Entri CD tertulis dalam urutan
/// yang sama dengan write.
fn patch_cd_ext_attrs(path: &str, entries: &[KmzEntry]) -> io::Result<()> {
    let mut f = OpenOptions::new().read(true).write(true).open(path)?;
    let file_len = f.metadata()?.len() as usize;
    let tail_start = file_len.saturating_sub(65_558);
    f.seek(SeekFrom::Start(tail_start as u64))?;
    let mut tail = Vec::with_capacity(file_len - tail_start);
    f.read_to_end(&mut tail)?;
    let Some(eocd) = tail.windows(4).rposition(|w| w == EOCD_SIG) else {
        return Ok(());
    };
    if eocd + 22 > tail.len() {
        return Ok(());
    }
    let cd_off = u32::from_le_bytes([
        tail[eocd + 16],
        tail[eocd + 17],
        tail[eocd + 18],
        tail[eocd + 19],
    ]) as usize;
    if cd_off >= file_len {
        return Ok(());
    }
    f.seek(SeekFrom::Start(cd_off as u64))?;
    let mut cd = Vec::with_capacity(file_len - cd_off);
    f.read_to_end(&mut cd)?;
    let mut pos = 0usize;
    let mut dirty = false;
    for e in entries {
        if pos + 46 > cd.len() || cd[pos..pos + 4] != CD_SIG {
            break;
        }
        let cur = u32::from_le_bytes([
            cd[pos + 38],
            cd[pos + 39],
            cd[pos + 40],
            cd[pos + 41],
        ]);
        if cur != e.ext_attr {
            cd[pos + 38..pos + 42].copy_from_slice(&e.ext_attr.to_le_bytes());
            dirty = true;
        }
        let nlen = u16::from_le_bytes([cd[pos + 28], cd[pos + 29]]) as usize;
        let elen = u16::from_le_bytes([cd[pos + 30], cd[pos + 31]]) as usize;
        let clen = u16::from_le_bytes([cd[pos + 32], cd[pos + 33]]) as usize;
        pos += 46 + nlen + elen + clen;
    }
    if dirty {
        f.seek(SeekFrom::Start(cd_off as u64))?;
        f.write_all(&cd)?;
    }
    Ok(())
}

pub fn write_all(path: &str, entries: &[KmzEntry]) -> io::Result<()> {
    let file = File::create(path)?;
    let mut zw = ZipWriter::new(file);
    for e in entries {
        let opt = SimpleFileOptions::default()
            .compression_method(e.method)
            .last_modified_time(e.modified.unwrap_or_default());
        zw.start_file(&e.name, opt)?;
        zw.write_all(&e.data)?;
    }
    zw.finish()?;
    patch_cd_ext_attrs(path, entries)?;
    Ok(())
}
