//! Compare equivalent binary snapshots without fetching a page.
use paint_api::display_list::{
    AxesScrollSensitivity, ScrollOffsets, ScrollTree, ScrollType, ScrollableNodeInfo,
    SpatialTreeNodeInfo, TouchAction,
};
use std::collections::HashMap;
use webrender_api::units::{LayoutPoint, LayoutRect, LayoutSize, LayoutVector2D};
use webrender_api::{ExternalScrollId, PipelineId};

fn add(tree: &mut ScrollTree, id: ExternalScrollId, offset: LayoutVector2D) {
    let rect =
        |size| LayoutRect::from_origin_and_size(LayoutPoint::zero(), LayoutSize::new(size, size));
    tree.add_scroll_tree_node(
        None,
        SpatialTreeNodeInfo::Scroll(ScrollableNodeInfo {
            external_id: id,
            content_rect: rect(1200.),
            clip_rect: rect(300.),
            scroll_sensitivity: AxesScrollSensitivity {
                x: ScrollType::Script,
                y: ScrollType::Script,
            },
            touch_action: TouchAction::Auto,
            offset,
            offset_changed: Default::default(),
        }),
    );
}

#[test]
fn compact_scroll_snapshot_resets_known_nodes_and_preserves_new_ones() {
    let mut source = ScrollTree::default();
    let mut target = ScrollTree::default();
    let mut old = HashMap::new();
    let moved = LayoutVector2D::new(20., 50.);
    for i in 0..100 {
        let id = ExternalScrollId(i, PipelineId(1, 2));
        let offset = if i == 5 {
            moved
        } else {
            LayoutVector2D::zero()
        };
        old.insert(id, offset);
        add(&mut source, id, offset);
        add(
            &mut target,
            id,
            if i == 8 {
                moved
            } else {
                LayoutVector2D::zero()
            },
        );
    }
    let other = ExternalScrollId(5, PipelineId(1, 3));
    old.insert(other, LayoutVector2D::zero());
    add(&mut source, other, LayoutVector2D::zero());
    add(&mut target, other, moved);
    let new_id = ExternalScrollId(101, PipelineId(1, 2));
    add(&mut target, new_id, moved);
    let before = bincode::serialize(&old).unwrap();
    let bytes = bincode::serialize(&source.scroll_offsets()).unwrap();
    println!(
        "101 scroll offsets: {} -> {} bytes",
        before.len(),
        bytes.len()
    );
    assert!(bytes.len() * 2 < before.len());
    let restored: ScrollOffsets = bincode::deserialize(&bytes).unwrap();
    target.set_all_scroll_offsets(&restored);
    for (id, offset) in old {
        assert_eq!(target.scroll_offset(id), Some(offset));
    }
    assert_eq!(target.scroll_offset(new_id), Some(moved));
}
