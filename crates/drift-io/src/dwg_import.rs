//! Reading DWG (R12 to R2018, AC1009–AC1032) with the acadrust crate.
//!
//! acadrust decodes the binary drawing into its document model and writes that back out as
//! ASCII DXF, which [`crate::dxf_import`] then reads like any other DXF file. Going through
//! DXF keeps one mapping from AutoCAD's entities to Drift's: DWG and DXF drawings come in
//! with the same layers, blocks, hatches, text, dimensions and layouts, and what Drift
//! can't hold is reported the same way.
// Reads files from anywhere: bad input is an error or is skipped, never a panic
// (tests/import_robustness.rs). Tests may unwrap.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::io::Cursor;

use acadrust::{DwgReadOptions, DwgReader, DxfWriter};

use crate::dxf_import::{DxfImport, decode, read_at as read_dxf};

/// Whether `bytes` look like a DWG file (they start with its version, `AC10..`).
pub fn is_dwg(bytes: &[u8]) -> bool {
    bytes.len() > 6 && bytes.starts_with(b"AC10") && bytes[4..6].iter().all(u8::is_ascii_digit)
}

/// The AutoCAD release a DWG file was saved by, from its version code.
fn release(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes.get(..6)? {
        b"AC1009" => "R12",
        b"AC1012" => "R13",
        b"AC1014" => "R14",
        b"AC1015" => "2000",
        b"AC1018" => "2004",
        b"AC1021" => "2007",
        b"AC1024" => "2010",
        b"AC1027" => "2013",
        b"AC1032" => "2018",
        _ => return None,
    })
}

/// The most a DWG read may decompress, in bytes. Sections of 2004-and-later files are
/// compressed and say how large they unpack to; a damaged or hostile file can claim far more
/// than any real drawing, and acadrust then fails the read instead of reserving it. Real
/// drawings unpack to a few times their file size, so this leaves room for a very large one.
const MAX_DECOMPRESSED_BYTES: usize = 1 << 30;

/// The drawing in a DWG file as ASCII DXF text. A file acadrust can't read whole is read
/// again leniently, skipping what is damaged; the second value says so.
pub fn to_dxf(bytes: &[u8]) -> Result<(String, bool), String> {
    to_dxf_within(bytes, MAX_DECOMPRESSED_BYTES)
}

/// [`to_dxf`], decompressing at most `budget` bytes.
fn to_dxf_within(bytes: &[u8], budget: usize) -> Result<(String, bool), String> {
    if !is_dwg(bytes) {
        return Err("not a DWG file".into());
    }
    let Some(release) = release(bytes) else {
        let code = String::from_utf8_lossy(&bytes[..6]);
        return Err(format!(
            "this DWG version ({code}) isn't one Drift can read"
        ));
    };
    let read = |options: DwgReadOptions| {
        unwinding(|| {
            DwgReader::from_stream_with_options(
                Cursor::new(bytes),
                options.with_max_decompressed_bytes(budget),
            )
            .read()
        })
    };
    let strict = read(DwgReadOptions::default())
        .map_err(|panic| format!("the reader failed: {panic}"))
        .and_then(|read| read.map_err(|e| e.to_string()));
    let (doc, partial) = match strict {
        Ok(doc) => (doc, false),
        Err(first) => {
            match read(DwgReadOptions::failsafe()) {
                // Something must have survived for the lenient read to count.
                Ok(Ok(doc)) if doc.entities().next().is_some() => (doc, true),
                _ => {
                    return Err(format!(
                        "could not read this AutoCAD {release} drawing: {first}"
                    ));
                }
            }
        }
    };
    let dxf = unwinding(|| DxfWriter::new(&doc).write_to_vec())
        .map_err(|panic| format!("the writer failed: {panic}"))
        .and_then(|written| written.map_err(|e| e.to_string()))
        .map_err(|e| format!("could not convert this AutoCAD {release} drawing: {e}"))?;
    Ok((decode(&dxf), partial))
}

/// Run `f`, turning a panic in it into its message: a bug in acadrust on a damaged file must
/// fail the import, not end the program (#287). The panic hook still runs (the app logs it).
/// The web build aborts on a panic (`panic = "abort"`), so there this catches nothing.
fn unwinding<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| {
        payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into())
    })
}

/// Read a DWG file. Files that don't say their units are read in `default_mm_per_unit`
/// (the document's display unit).
pub fn read(bytes: &[u8], default_mm_per_unit: f64) -> Result<DxfImport, String> {
    read_at(bytes, default_mm_per_unit, 1.0)
}

/// Read a DWG file as [`read`] does, drawn at 1 : `drawn_at`.
pub fn read_at(bytes: &[u8], default_mm_per_unit: f64, drawn_at: f64) -> Result<DxfImport, String> {
    read_with_text(bytes, default_mm_per_unit, drawn_at).map(|(import, _)| import)
}

/// [`read_at`], and the DXF text the file was read as: for what else reads it (the 3D faces
/// it holds, [`crate::model::cad`]) without decoding the file again.
pub fn read_with_text(
    bytes: &[u8],
    default_mm_per_unit: f64,
    drawn_at: f64,
) -> Result<(DxfImport, String), String> {
    let (text, partial) = to_dxf(bytes)?;
    let mut import = read_dxf(&text, default_mm_per_unit, drawn_at)?;
    if partial {
        import.notes.insert(
            0,
            "Parts of this DWG file are damaged or in a form Drift can't read yet; the rest \
             came in."
                .into(),
        );
    }
    Ok((import, text))
}

/// A box `w` × `d` × `h` drawn as six 3D faces, as a DWG drawing: for tests of what is read
/// from one.
#[cfg(any(test, feature = "test-support"))]
pub fn box_of_faces([w, d, h]: [f64; 3]) -> Vec<u8> {
    use acadrust::entities::{EntityType, Face3D};
    use acadrust::types::{DxfVersion, Vector3};
    let corner = |i: usize| {
        let pick = |bit: usize, v: f64| if i & bit == 0 { 0.0 } else { v };
        Vector3::new(pick(1, w), pick(2, d), pick(4, h))
    };
    let mut doc = acadrust::CadDocument::with_version(DxfVersion::AC1032);
    for [a, b, c, d] in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ] {
        let face = Face3D::new(corner(a), corner(b), corner(c), corner(d));
        let _ = doc.add_entity(EntityType::Face3D(face));
    }
    acadrust::DwgWriter::write_to_vec(&doc).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use acadrust::entities::{Circle, EntityType, Line, Text};
    use acadrust::types::{DxfVersion, Vector3};
    use acadrust::{CadDocument, DwgWriter};
    use drift_core::{DVec2, Shape};

    use super::*;

    /// A drawing saved as DWG by acadrust, in `version`.
    fn dwg(version: DxfVersion) -> Vec<u8> {
        let mut doc = CadDocument::with_version(version);
        doc.add_entity(EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, 100.0, 50.0, 0.0,
        )))
        .unwrap();
        doc.add_entity(EntityType::Circle(Circle::from_coords(
            20.0, 30.0, 0.0, 5.0,
        )))
        .unwrap();
        let text = Text::with_value("Hello", Vector3::new(10.0, 10.0, 0.0)).with_height(2.5);
        doc.add_entity(EntityType::Text(text)).unwrap();
        DwgWriter::write_to_vec(&doc).unwrap()
    }

    #[test]
    fn dwg_files_come_in_like_dxf_ones() {
        for version in [
            DxfVersion::AC1015,
            DxfVersion::AC1018,
            DxfVersion::AC1021,
            DxfVersion::AC1024,
            DxfVersion::AC1027,
            DxfVersion::AC1032,
        ] {
            let bytes = dwg(version);
            assert!(is_dwg(&bytes), "{version:?}");
            let import = read(&bytes, 1.0).unwrap_or_else(|e| panic!("{version:?}: {e}"));
            // The file's units are its own: compare in them.
            let Some(Shape::Line { a, b }) = import
                .entities
                .iter()
                .map(|e| &e.shape)
                .find(|s| matches!(s, Shape::Line { .. }))
            else {
                panic!("{version:?}: no line in {:?}", import.entities);
            };
            let k = b.x / 100.0;
            assert!(k > 0.0, "{version:?}");
            assert!(a.length() < 1e-9 && (*b - DVec2::new(100.0, 50.0) * k).length() < 1e-6);
            assert!(
                import.entities.iter().any(|e| matches!(e.shape,
                    Shape::Circle { center, radius }
                        if (center - DVec2::new(20.0, 30.0) * k).length() < 1e-6
                            && (radius - 5.0 * k).abs() < 1e-6)),
                "{version:?}: no circle"
            );
            assert!(
                import.texts.iter().any(|t| t.text == "Hello"),
                "{version:?}: no text in {:?}",
                import.texts
            );
            assert!(
                import.notes.iter().all(|n| !n.contains("damaged")),
                "{version:?}"
            );
        }
    }

    #[test]
    fn a_read_past_its_budget_fails_cleanly() {
        let bytes = dwg(DxfVersion::AC1018);
        assert!(to_dxf_within(&bytes, MAX_DECOMPRESSED_BYTES).is_ok());
        let err = to_dxf_within(&bytes, 64).unwrap_err();
        assert!(
            err.contains("could not read this AutoCAD 2004 drawing"),
            "{err}"
        );
    }

    #[test]
    fn a_panic_is_an_error_with_its_message() {
        assert_eq!(unwinding(|| 7), Ok(7));
        assert_eq!(
            unwinding(|| -> u8 { panic!("bad handle") }),
            Err("bad handle".into())
        );
        let n = 3;
        assert_eq!(
            unwinding(|| -> u8 { panic!("{n} bad handles") }),
            Err("3 bad handles".into())
        );
    }

    #[test]
    fn other_files_say_what_is_wrong() {
        assert!(
            read(b"0\nSECTION\n", 1.0)
                .unwrap_err()
                .contains("not a DWG")
        );
        assert!(
            read(b"AC1099 and more", 1.0)
                .unwrap_err()
                .contains("AC1099")
        );
        // A DWG header with nothing after it.
        assert!(read(b"AC1032\0\0\0\0\0\0", 1.0).is_err());
    }

    /// 3D faces in a DWG reach the model reader through the DXF text it is read as: a box
    /// of six faces and a pyramid as a polyface mesh, in every version written.
    #[test]
    fn a_dwg_of_3d_faces_is_read_as_a_model() {
        use acadrust::entities::{Face3D, PolyfaceFace, PolyfaceMesh};
        let corner = |i: usize| {
            let pick = |bit: usize, v: f64| if i & bit == 0 { 0.0 } else { v };
            Vector3::new(pick(1, 60.0), pick(2, 40.0), pick(4, 90.0))
        };
        for version in [DxfVersion::AC1015, DxfVersion::AC1018, DxfVersion::AC1032] {
            let mut doc = CadDocument::with_version(version);
            for [a, b, c, d] in [
                [0, 2, 3, 1],
                [4, 5, 7, 6],
                [0, 1, 5, 4],
                [2, 6, 7, 3],
                [0, 4, 6, 2],
                [1, 3, 7, 5],
            ] {
                let face = Face3D::new(corner(a), corner(b), corner(c), corner(d));
                doc.add_entity(EntityType::Face3D(face)).unwrap();
            }
            let mut pyramid = PolyfaceMesh::new();
            for [x, y, z] in [
                [100.0, 0.0, 0.0],
                [110.0, 0.0, 0.0],
                [110.0, 10.0, 0.0],
                [100.0, 10.0, 0.0],
                [105.0, 5.0, 8.0],
            ] {
                pyramid.add_vertex_xyz(x, y, z);
            }
            pyramid.add_face(PolyfaceFace::quad(1, 4, 3, 2));
            for [a, b] in [[1, 2], [2, 3], [3, 4], [4, 1]] {
                pyramid.add_face(PolyfaceFace::triangle(a, b, 5));
            }
            doc.add_entity(EntityType::PolyfaceMesh(pyramid)).unwrap();
            let bytes = DwgWriter::write_to_vec(&doc).unwrap();
            let (text, partial) = to_dxf(&bytes).unwrap();
            assert!(!partial, "{version:?}");
            let model = crate::model::cad::model(&text);
            assert_eq!(model.mesh.triangles.len(), 12 + 6, "{version:?}");
            let (lo, hi) = model.mesh.bounds();
            assert_eq!(lo, drift_core::DVec3::ZERO, "{version:?}");
            assert_eq!(hi, drift_core::DVec3::new(110.0, 40.0, 90.0), "{version:?}");
        }
    }
}
