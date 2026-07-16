//! Read PNG dimensions from the IHDR header — 24 bytes is all we need, so
//! no image-decoding dependency.

use std::io::Read;
use std::path::Path;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Extract (width, height) from the start of a PNG byte stream.
/// Layout: 8-byte signature, 4-byte chunk length, "IHDR", width u32 BE,
/// height u32 BE — dimensions live at bytes 16..24.
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

/// Read just enough of the file to get its dimensions.
pub fn file_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut header = [0u8; 24];
    let mut file = std::fs::File::open(path).ok()?;
    file.read_exact(&mut header).ok()?;
    dimensions(&header)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = SIGNATURE.to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn parses_dimensions_from_valid_header() {
        assert_eq!(dimensions(&valid_header(1179, 2556)), Some((1179, 2556)));
    }

    #[test]
    fn rejects_bad_signature() {
        let mut bytes = valid_header(10, 20);
        bytes[0] = 0x00;
        assert_eq!(dimensions(&bytes), None);
    }

    #[test]
    fn rejects_short_buffer() {
        let bytes = valid_header(10, 20);
        assert_eq!(dimensions(&bytes[..23]), None);
    }

    #[test]
    fn rejects_non_ihdr_first_chunk() {
        let mut bytes = valid_header(10, 20);
        bytes[12..16].copy_from_slice(b"IDAT");
        assert_eq!(dimensions(&bytes), None);
    }

    #[test]
    fn file_dimensions_reads_fixture_and_rejects_empty() {
        let dir = std::env::temp_dir().join(format!("clios-png-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.png");
        std::fs::write(&good, valid_header(828, 1792)).unwrap();
        assert_eq!(file_dimensions(&good), Some((828, 1792)));

        let empty = dir.join("empty.png");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(file_dimensions(&empty), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
