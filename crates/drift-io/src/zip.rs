//! A .zip of files as they are (not compressed: a PDF is already): how a browser is given
//! several files at once.

/// The CRC-32 each file in a .zip has.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in data {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// `files`, by name, in one .zip. `None` if they are more than a plain one holds (4 GB, or
/// 65,535 of them).
pub fn write(files: &[(String, Vec<u8>)]) -> Option<Vec<u8>> {
    // (A date it can say: 1 January 1980. What it was is the drawing's to tell.)
    const DATE: u16 = 0x21;
    /// Names are UTF-8.
    const FLAGS: u16 = 0x800;
    const VERSION: u16 = 20;
    let mut out = Vec::new();
    let mut directory = Vec::new();
    let count = u16::try_from(files.len()).ok().filter(|n| *n < u16::MAX)?;
    for (name, data) in files {
        let at = u32::try_from(out.len()).ok()?;
        let size = u32::try_from(data.len()).ok()?;
        let name_len = u16::try_from(name.len()).ok()?;
        // What both say of it: from the version it needs to its name's length.
        let mut both = Vec::new();
        for v in [VERSION, FLAGS, 0, 0, DATE] {
            both.extend(v.to_le_bytes());
        }
        for v in [crc32(data), size, size] {
            both.extend(v.to_le_bytes());
        }
        both.extend(name_len.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&both);
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(data);
        directory.extend(b"PK\x01\x02");
        directory.extend(VERSION.to_le_bytes());
        directory.extend(&both);
        // (Nothing more of it: no extra, no comment, on the first disk, no attributes.)
        directory.extend([0; 12]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let at = u32::try_from(out.len()).ok()?;
    let size = u32::try_from(directory.len()).ok()?;
    out.extend(directory);
    out.extend(b"PK\x05\x06");
    for v in [0, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    for v in [size, at] {
        out.extend(v.to_le_bytes());
    }
    out.extend(0u16.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(b: &[u8]) -> usize {
        b.iter().rev().fold(0, |n, b| (n << 8) | usize::from(*b))
    }

    #[test]
    fn a_zip_holds_its_files_as_they_are() {
        // (The check value of CRC-32.)
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let files = [
            ("A-101 Ground floor.pdf".to_owned(), b"%PDF one".to_vec()),
            ("Plān 平面.pdf".to_owned(), Vec::new()),
            ("A-103.pdf".to_owned(), vec![0; 700]),
        ];
        let zip = write(&files).unwrap();
        // Read from its end, as a reader does.
        let end = &zip[zip.len() - 22..];
        assert!(end.starts_with(b"PK\x05\x06"));
        assert_eq!((number(&end[8..10]), number(&end[10..12])), (3, 3));
        let mut at = number(&end[16..20]);
        assert_eq!(at + number(&end[12..16]), zip.len() - 22);
        for (name, data) in &files {
            let d = &zip[at..];
            assert!(d.starts_with(b"PK\x01\x02"));
            assert_eq!(number(&d[8..10]) & 0x800, 0x800, "its name is UTF-8");
            assert_eq!(number(&d[16..20]), crc32(data) as usize);
            assert_eq!(
                (number(&d[20..24]), number(&d[24..28])),
                (data.len(), data.len())
            );
            let len = number(&d[28..30]);
            assert_eq!(&d[46..46 + len], name.as_bytes());
            let file = &zip[number(&d[42..46])..];
            assert!(file.starts_with(b"PK\x03\x04"));
            assert_eq!(number(&file[26..28]), len);
            assert_eq!(&file[30..30 + len], name.as_bytes());
            assert_eq!(&file[30 + len..30 + len + data.len()], &data[..]);
            at += 46 + len;
        }
        assert_eq!(write(&[]).unwrap().len(), 22);
    }
}
