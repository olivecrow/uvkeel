use glam::DVec3;
use std::sync::atomic::{AtomicBool, Ordering};
use uv_tools::{
    error::UvError,
    selection::{Index, MatchBy, Options, Seeds},
};

const POS: [DVec3; 4] = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::NEG_Y];
const IDS: [u32; 6] = [0, 1, 2, 1, 0, 3];
const UV: [[f64; 2]; 6] = [
    [0., 0.],
    [1., 0.],
    [0., 1.],
    [1., -0.],
    [-0., 0.],
    [0., -1.],
];

#[test]
fn coincident_weld_splits_remain_addressable_inside_one_chart() {
    let cancel = AtomicBool::new(false);
    let index = Index::new(
        &POS,
        &IDS,
        &[12, 12],
        &UV,
        Some(&[0, 1, 2, 3, 4, 5]),
        &cancel,
    )
    .unwrap();
    assert_eq!(index.vertex_corner(4), Some(4));
    let single = index
        .select(&Seeds::EdgeCorners(vec![3]), Options::default(), &cancel)
        .unwrap();
    assert_eq!(single.corners, [3, 4]);
    assert_eq!(single.vertex_count, 2);
    for by in [MatchBy::Mesh, MatchBy::Position3d, MatchBy::PositionUv] {
        let both = index
            .shared(&Seeds::EdgeCorners(vec![3]), by, Some(12), &cancel)
            .unwrap();
        assert_eq!(both.corners, [0, 1, 3, 4]);
        assert_eq!(both.elements.len(), 2);
        assert_eq!(both.elements[0].reversed, Some(true));
        assert!(!both.elements[0].seed && both.elements[0].same_mesh);
        assert!(both.elements[1].seed);
        let vertices = index
            .shared(&Seeds::VertexCorners(vec![0]), by, None, &cancel)
            .unwrap();
        assert_eq!(vertices.corners, [0, 4]);
    }
    let continuous = Index::new(&POS, &IDS, &[12, 12], &UV, None, &cancel).unwrap();
    assert_eq!(continuous.vertex_corner(4), Some(0));
    let edge = continuous
        .shared(
            &Seeds::Edges(vec![[0, 1]]),
            MatchBy::Position3d,
            None,
            &cancel,
        )
        .unwrap();
    assert_eq!(edge.vertex_count, 2);
    assert_eq!(edge.elements.len(), 1);
    assert_eq!(&edge.elements[0].incidents[..], &[0, 3]);
}

#[test]
fn different_indices_with_identical_weld_and_uv_do_not_merge() {
    let cancel = AtomicBool::new(false);
    let pos = [
        DVec3::ZERO,
        DVec3::X,
        DVec3::Y,
        DVec3::X,
        DVec3::ZERO,
        DVec3::NEG_Y,
    ];
    let index = Index::new(
        &pos,
        &[0, 1, 2, 3, 4, 5],
        &[0, 0],
        &UV,
        Some(&[0, 1, 2, 1, 0, 3]),
        &cancel,
    )
    .unwrap();
    let seed = Seeds::Edges(vec![[0, 1]]);
    assert_eq!(
        index
            .shared(&seed, MatchBy::Mesh, None, &cancel)
            .unwrap()
            .corners,
        [0, 1]
    );
    for by in [MatchBy::Position3d, MatchBy::PositionUv] {
        let r = index.shared(&seed, by, None, &cancel).unwrap();
        assert_eq!(r.vertex_count, 4);
        assert_eq!(r.elements.len(), 2);
        assert!(!r.elements[1].same_mesh);
        assert_eq!(r.elements[1].reversed, Some(true));
    }
}

#[test]
fn collapsed_matching_coordinates_have_no_implied_direction() {
    let cancel = AtomicBool::new(false);
    let index = Index::new(&POS, &IDS, &[0, 4], &[[0., 0.]; 6], None, &cancel).unwrap();
    let edge = Seeds::EdgeCorners(vec![0]);
    let stacked = index
        .shared(&edge, MatchBy::PositionUv, None, &cancel)
        .unwrap();
    assert_eq!(stacked.elements.len(), 6);
    assert!(stacked.elements.iter().all(|e| e.reversed.is_none()));
    let mesh = index.shared(&edge, MatchBy::Mesh, None, &cancel).unwrap();
    assert_eq!(mesh.elements.len(), 2);
    assert_eq!(mesh.elements[1].reversed, Some(true));
}

#[test]
fn nonmanifold_incidents_do_not_duplicate_an_element() {
    let cancel = AtomicBool::new(false);
    let ids = IDS.repeat(64);
    let uv = UV.repeat(64);
    let index = Index::new(&POS, &ids, &[9; 128], &uv, None, &cancel).unwrap();
    let edge = index
        .shared(&Seeds::Edges(vec![[1, 0]]), MatchBy::Mesh, None, &cancel)
        .unwrap();
    assert_eq!(edge.elements.len(), 1);
    assert_eq!(edge.elements[0].incidents.len(), 128);
    assert_eq!(edge.corners.len(), 256);
    assert_eq!(edge.vertex_count, 2);
}

#[test]
fn invalid_inputs_and_cancellation_are_rejected() {
    let cancel = AtomicBool::new(false);
    assert!(Index::new(&POS, &IDS, &[0], &UV, None, &cancel).is_err());
    assert!(Index::new(&POS[..3], &IDS, &[0, 1], &UV, None, &cancel).is_err());
    assert!(Index::new(&POS, &IDS, &[0, 1], &UV, Some(&[0]), &cancel).is_err());
    assert!(Index::new(&POS, &IDS, &[0, 1], &[[0., f64::NAN]; 6], None, &cancel).is_err());
    let index = Index::new(&POS, &IDS, &[0, 1], &UV, None, &cancel).unwrap();
    for seeds in [
        Seeds::VertexCorners(vec![]),
        Seeds::EdgeCorners(vec![0, 6]),
        Seeds::Vertices(vec![3, 4]),
        Seeds::Edges(vec![[2, 3]]),
        Seeds::Edges(vec![[0, 1]]),
    ] {
        assert_eq!(
            index
                .select(&seeds, Options::default(), &cancel)
                .unwrap_err(),
            UvError::InvalidInput
        );
    }
    cancel.store(true, Ordering::Relaxed);
    assert_eq!(
        index
            .shared(&Seeds::Vertices(vec![0]), MatchBy::Mesh, None, &cancel)
            .unwrap_err(),
        UvError::Cancelled
    );
    assert!(matches!(
        Index::new(&POS, &IDS, &[0, 1], &UV, None, &cancel),
        Err(UvError::Cancelled)
    ));
}
