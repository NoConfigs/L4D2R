# bevy_ui 0.19.1 patch

`vendor/bevy_ui` is crates.io bevy_ui 0.19.1 with one change in
`src/layout/mod.rs` (marked "L4D2 rewrite patch").

`ui_layout_system` walks every UI node's geometry
(`update_uinode_geometry_recursive`) every frame, including subtrees under
`Display::None`. The game keeps its menu pages spawned and hidden while
playing, so the walk cost ~1 ms of a ~11 ms desktop frame (engine::ui_layout
1.4 ms, c1m1, 2 December 2026).

The patch stops descending below a node whose `Node` is `Display::None` and
unchanged since the last layout (`Ref<Node>::is_changed`). The frame a node
is hidden (or spawned hidden) still walks its subtree, so descendants get
taffy's zero-size layout; showing it again changes the `Node`, which walks it
in full. Taffy structure syncing (`update_children_recursively`) is unchanged.

To drop the patch, remove `bevy_ui` from `[patch.crates-io]` in Cargo.toml.
