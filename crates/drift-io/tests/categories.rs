//! Categories and heights in a file (54.29, #1020): what is written, and what is read of a
//! file that says what can't be so.

use drift_core::{Block, Category, Document, Height, ValueSet};
use drift_io::{Metadata, load_with_notes, save};

/// A drawing with a category of each kind, a block of one with a height of its own, and a
/// block with a tall type.
fn drawing() -> Document {
    let mut doc = Document::new();
    let casework = doc.add_category(Category::new("Casework", Some(Height::to(900.0))));
    doc.add_category(Category::new("Symbols", None));
    doc.add_block(Block {
        name: "Wall Cabinet".into(),
        category: Some(casework),
        height: Some(Height::between(1400.0, 2100.0)),
        ..Default::default()
    });
    doc.add_block(Block {
        name: "Plain".into(),
        ..Default::default()
    });
    doc
}

fn read(text: &str) -> Document {
    let (doc, _, notes) = load_with_notes(text).expect("it loads");
    assert_eq!(notes, Vec::<String>::new());
    doc
}

#[test]
fn categories_and_heights_are_read_as_written() {
    let doc = drawing();
    let text = save(&doc, &Metadata::default());
    let back = read(&text);
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
    // A drawing without categories writes nothing of them.
    let plain = save(&Document::new(), &Metadata::default());
    assert!(!plain.contains("categories") && !plain.contains("\"category\""));
}

#[test]
fn what_a_file_says_that_cant_be_so_is_read_as_none() {
    let text = save(&drawing(), &Metadata::default());
    let cabinet = |doc: &Document| {
        let id = doc.block_named("Wall Cabinet").expect("the cabinet");
        doc.block(id).expect("the cabinet").clone()
    };
    assert!(text.contains(r#""bottom":1400.0,"height":700.0"#), "{text}");

    // A block of a category the drawing doesn't have is of none.
    let id = cabinet(&read(&text)).category.expect("a category");
    let lost = text.replace(&format!(r#""category":"{id}""#), r#""category":"k9999""#);
    assert_ne!(lost, text);
    assert_eq!(cabinet(&read(&lost)).category, None);

    // A top below the bottom, and half a height, are no height.
    let upside_down = text.replace(r#""height":700.0"#, r#""height":-700.0"#);
    assert_eq!(cabinet(&read(&upside_down)).height, None);
    let half = text.replace(r#""bottom":1400.0,"#, "");
    assert_eq!(cabinet(&read(&half)).height, None);
    let on_category = text.replace(r#""bottom":0.0,"height":900.0"#, r#""height":900.0"#);
    assert_ne!(on_category, text);
    let casework = read(&on_category)
        .category_called("Casework")
        .expect("casework");
    assert_eq!(
        read(&on_category).category(casework).expect("it").height,
        None
    );

    // Two categories of one name: the second gets a name of its own.
    let twice = text.replace(r#""name":"Symbols""#, r#""name":"casework""#);
    let names: Vec<String> = (read(&twice).categories())
        .map(|(_, c)| c.name.clone())
        .collect();
    assert_eq!(names, ["Casework", "casework 2"]);
}

/// Only a type has a height: one written on a copy's own values is passed over. (A set
/// is only read of a block with a sketch, so this goes through the fixture's table.)
#[test]
fn a_height_on_a_copys_own_values_is_passed_over() {
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/v54.29.drift");
    let text = std::fs::read_to_string(fixture).expect("the fixture");
    let table = |doc: &Document| {
        let id = doc.block_named("Table").expect("the table");
        doc.block(id).expect("the table").clone()
    };
    let sets = table(&read(&text)).sets;
    let high = |sets: &std::collections::BTreeMap<u32, ValueSet>, id| sets[&id].height;
    assert_eq!(high(&sets, 1), Some(Height::to(900.0)));
    assert_eq!((high(&sets, 2), high(&sets, 3)), (None, None));
    // The same height written on the set that is a copy's own values (it has a `base`).
    let own = text.replace(r#""base":1"#, r#""base":1,"bottom":0.0,"height":900.0"#);
    assert_ne!(own, text);
    assert_eq!(high(&table(&read(&own)).sets, 3), None);
}
