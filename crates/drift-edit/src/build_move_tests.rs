//! Moves, turns and copies of wall and opening picks (#589 step 4): what moves itself, and
//! openings picked alone sliding along their walls.

use super::*;

#[test]
fn moves_take_centrelines_and_slide_openings_picked_alone() {
    let (mut ed, l, t, o) = l_and_t();
    let o2 = ed.place_opening(t, 0, 600.0).expect("a door in the T");
    let centre = ed.wall_curves(l);
    let tee = ed.wall_curves(t);
    let faces: Vec<EntityId> = made(&ed, l, |p| matches!(p, Part::Left | Part::Right))
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    let corners: Vec<EntityId> = ed
        .doc
        .wall(l)
        .unwrap()
        .made
        .points
        .values()
        .copied()
        .collect();
    let door: Vec<EntityId> = ed
        .build_picks(BuildObject::Opening(o))
        .into_iter()
        .collect();
    let door2: Vec<EntityId> = ed
        .build_picks(BuildObject::Opening(o2))
        .into_iter()
        .collect();
    let slides = |ids: Vec<EntityId>, slides: Vec<OpeningId>| Movable { ids, slides };
    // What the wall makes follows its centreline: alone, nothing moves.
    assert_eq!(
        ed.movable_ids(&[&faces[..], &corners].concat()),
        Movable::default()
    );
    assert_eq!(
        ed.movable_ids(&[&centre[..], &faces].concat()),
        slides(centre.clone(), vec![])
    );
    // A door alone slides; with its wall it goes with the wall.
    assert_eq!(ed.movable_ids(&door), slides(vec![], vec![o]));
    assert_eq!(
        ed.movable_ids(&[&centre[..], &door].concat()),
        slides(centre.clone(), vec![])
    );
    // Doors in two walls both slide; one whose wall moves goes with it.
    assert_eq!(
        ed.movable_ids(&[&door[..], &door2].concat()),
        slides(vec![], vec![o, o2])
    );
    assert_eq!(
        ed.movable_ids(&[&door[..], &door2, &tee].concat()),
        slides(tee.clone(), vec![o])
    );
    // One end of its segment only stretches it: the door slides. Both ends move the
    // segment, and the door with it.
    let Some(EntityKind::Line { a, b }) = ed.doc.get(centre[1]).map(|e| e.kind) else {
        panic!("a line");
    };
    assert_eq!(
        ed.movable_ids(&[&[a][..], &door].concat()),
        slides(vec![a], vec![o])
    );
    assert_eq!(
        ed.movable_ids(&[&[a, b][..], &door].concat()),
        slides(vec![a, b], vec![])
    );
}
