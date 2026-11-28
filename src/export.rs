//! ZIP export for the current site.
//!
//! The browser build could hand the person a downloadable archive built from
//! its in-memory files. The native programme keeps real files on disk, so this
//! module walks the open site and writes the same kind of archive: a standard
//! ZIP containing every page, stylesheet, script and asset under the site
//! root. Entries are stored (method 0), which keeps the writer small and makes
//! the archive readable by Explorer, Finder and every usual unzip tool.
//!
//! Deployment (FTP/SFTP) is a separate, simulated workflow. This archive is
//! the honest local equivalent: a complete copy the person can upload or move
//! elsewhere themselves.

use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

/// Folders that are never part of a published website.
fn skip_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | ".svn" | ".hg" | "node_modules" | "__pycache__"
    )
}

fn skip_file(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".ds_store" | "thumbs.db" | "desktop.ini"
    )
}

/// CRC-32 (the polynomial used by ZIP and PNG).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// Build a store-only ZIP archive from `(relative path, bytes)` entries.
///
/// The names use forward slashes and are made relative so an archive can never
/// unpack outside the folder the person chooses. The DOS timestamp is fixed to
/// 1980-01-01 because the archive is a snapshot, not a history: every unzip
/// tool accepts it and the output stays byte-for-byte reproducible.
pub fn build_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut local = Vec::new();
    let mut central = Vec::new();
    let mut written = 0usize;
    let mut count = 0u16;

    for (name, data) in entries {
        let clean = name.replace('\\', "/");
        let clean = clean.trim_start_matches('/');
        if clean.is_empty() || clean.split('/').any(|part| part == "..") {
            continue;
        }
        let name_bytes = clean.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;

        put_u32(&mut local, 0x0403_4b50);
        put_u16(&mut local, 20); // version needed
        put_u16(&mut local, 0x0800); // UTF-8 names
        put_u16(&mut local, 0); // stored
        put_u16(&mut local, 0); // time
        put_u16(&mut local, 0x0021); // 1980-01-01
        put_u32(&mut local, crc);
        put_u32(&mut local, size);
        put_u32(&mut local, size);
        put_u16(&mut local, name_bytes.len() as u16);
        put_u16(&mut local, 0); // extra length
        local.extend_from_slice(name_bytes);
        local.extend_from_slice(data);

        put_u32(&mut central, 0x0201_4b50);
        put_u16(&mut central, 20); // made by
        put_u16(&mut central, 20); // version needed
        put_u16(&mut central, 0x0800);
        put_u16(&mut central, 0);
        put_u16(&mut central, 0);
        put_u16(&mut central, 0x0021);
        put_u32(&mut central, crc);
        put_u32(&mut central, size);
        put_u32(&mut central, size);
        put_u16(&mut central, name_bytes.len() as u16);
        put_u16(&mut central, 0); // extra
        put_u16(&mut central, 0); // comment
        put_u16(&mut central, 0); // disk
        put_u16(&mut central, 0); // internal attributes
        put_u32(&mut central, 0); // external attributes
        put_u32(&mut central, written as u32);
        central.extend_from_slice(name_bytes);

        written += 30 + name_bytes.len() + data.len();
        count = count.saturating_add(1);
    }

    let mut out = local;
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    put_u32(&mut out, 0x0605_4b50);
    put_u16(&mut out, 0); // this disk
    put_u16(&mut out, 0); // disk with central directory
    put_u16(&mut out, count);
    put_u16(&mut out, count);
    put_u32(&mut out, central.len() as u32);
    put_u32(&mut out, central_offset);
    put_u16(&mut out, 0); // comment length
    out
}

/// Write every file under `root` into a ZIP at `dest`.
///
/// Returns the number of files and the archive size. The archive is written
/// beside its destination first and renamed only after it is complete, so a
/// failed export never leaves a half-written `.zip` where the person expects a
/// usable one.
pub fn export_site_zip(root: &Path, dest: &Path) -> Result<(usize, u64), String> {
    if !root.is_dir() {
        return Err("Open a site folder first".into());
    }
    let root = fs::canonicalize(root).map_err(|e| format!("Cannot read the site folder: {e}"))?;
    let dest_abs = absolute_target(dest);
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();

    let walker = WalkDir::new(&root).follow_links(false).into_iter();
    for entry in walker.filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        if e.file_type().is_dir() {
            !skip_dir(&name)
        } else {
            !skip_file(&name)
        }
    }) {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path == dest_abs {
            continue;
        }
        let Ok(rel) = path.strip_prefix(&root) else {
            continue;
        };
        let name = rel.to_string_lossy().replace('\\', "/");
        match fs::read(path) {
            Ok(bytes) => entries.push((name, bytes)),
            Err(e) => return Err(format!("Could not read {}: {e}", rel.display())),
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let count = entries.len();
    let archive = build_zip(&entries);

    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let temp = parent.join(format!(
        ".{}.part",
        dest.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "site.zip".into())
    ));
    fs::write(&temp, &archive).map_err(|e| format!("Could not write the archive: {e}"))?;
    if let Err(e) = fs::rename(&temp, dest) {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not save the archive: {e}"));
    }
    Ok((count, archive.len() as u64))
}

/// A destination may not exist yet, so make its parent absolute and keep the
/// final name. This is only used to avoid archiving the archive itself.
fn absolute_target(dest: &Path) -> PathBuf {
    if dest.is_absolute() {
        return dest.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(dest))
        .unwrap_or_else(|_| dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_known_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn archive_has_local_and_central_records() {
        let zip = build_zip(&[
            ("index.html".into(), b"<h1>Hello</h1>".to_vec()),
            ("css/site.css".into(), b"body{color:#222}".to_vec()),
        ]);
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        assert!(zip.windows(4).any(|w| w == b"PK\x01\x02"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
        // Stored data appears literally inside the archive.
        assert!(zip.windows(5).any(|w| w == b"Hello"));
    }

    fn u16_at(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([bytes[at], bytes[at + 1]])
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    }

    #[test]
    fn archive_index_points_at_stored_data() {
        let entries = vec![
            ("index.html".to_string(), b"<h1>Hello</h1>".to_vec()),
            ("img/photo.bin".to_string(), vec![0u8, 255, 10, 13, 42]),
        ];
        let zip = build_zip(&entries);
        let eocd = zip
            .windows(4)
            .rposition(|w| w == b"PK\x05\x06")
            .expect("end record");
        let count = u16_at(&zip, eocd + 10) as usize;
        assert_eq!(count, entries.len());
        let central_size = u32_at(&zip, eocd + 12) as usize;
        let central_offset = u32_at(&zip, eocd + 16) as usize;
        assert_eq!(central_offset + central_size, eocd);

        let mut at = central_offset;
        for (expected_name, expected_data) in &entries {
            assert_eq!(&zip[at..at + 4], b"PK\x01\x02");
            let crc = u32_at(&zip, at + 16);
            let size = u32_at(&zip, at + 20) as usize;
            let name_len = u16_at(&zip, at + 28) as usize;
            let extra_len = u16_at(&zip, at + 30) as usize;
            let comment_len = u16_at(&zip, at + 32) as usize;
            let local_at = u32_at(&zip, at + 42) as usize;
            let name = std::str::from_utf8(&zip[at + 46..at + 46 + name_len]).unwrap();
            assert_eq!(name, expected_name);
            assert_eq!(size, expected_data.len());

            assert_eq!(&zip[local_at..local_at + 4], b"PK\x03\x04");
            let local_name_len = u16_at(&zip, local_at + 26) as usize;
            let local_extra_len = u16_at(&zip, local_at + 28) as usize;
            let data_at = local_at + 30 + local_name_len + local_extra_len;
            let data = &zip[data_at..data_at + size];
            assert_eq!(data, expected_data.as_slice());
            assert_eq!(crc, crc32(data));

            at += 46 + name_len + extra_len + comment_len;
        }
    }

    #[test]
    fn archive_rejects_parent_traversal() {
        let zip = build_zip(&[("../outside.txt".into(), b"no".to_vec())]);
        let end = &zip[zip.len() - 22..];
        assert_eq!(u16::from_le_bytes([end[10], end[11]]), 0);
    }

    #[test]
    fn export_writes_files_and_skips_git() {
        let base = std::env::temp_dir().join(format!(
            "webcraft-export-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let site = base.join("site");
        fs::create_dir_all(site.join("css")).unwrap();
        fs::create_dir_all(site.join(".git")).unwrap();
        fs::write(site.join("index.html"), "<p>hi</p>").unwrap();
        fs::write(site.join("css").join("site.css"), "p{color:red}").unwrap();
        fs::write(site.join(".git").join("config"), "secret").unwrap();
        let dest = base.join("site.zip");

        let (count, bytes) = export_site_zip(&site, &dest).unwrap();
        assert_eq!(count, 2);
        assert!(bytes > 100);
        assert!(dest.is_file());
        let archive = fs::read(&dest).unwrap();
        assert!(archive.windows(8).any(|w| w == b"site.css"));
        assert!(!archive.windows(6).any(|w| w == b"config"));

        let _ = fs::remove_dir_all(&base);
    }
}
