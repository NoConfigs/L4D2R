# wgpu-hal 29.0.4 patch (L4D2 rewrite)

Copied from crates.io 29.0.4 and patched via `[patch.crates-io]` in Cargo.toml.

Problem (Metal/iOS): vertex buffers were bound at slots `max_vertex_buffers - 1 - i`
(15, 14, ...) because `max_vertex_buffers` is capped at 16, while shader resources
count up from slot 0 and the vertex stage always reserves one more slot for the
"sizes" buffer. The overflow check did not count that slot, so a vertex stage with
15 resource buffers put the sizes buffer and vertex buffer 0 both at slot 15 and
the Metal compiler failed: `cannot reserve 'buffer' resource location at index 15`
(seen on iPhone in c2m1_highway, `pbr_opaque_mesh_pipeline`).

Change (src/metal/device.rs, src/metal/command.rs): vertex buffers use
`max_buffers_per_stage - 1 - i` (30, 29, ...), Metal's real 31-slot table, and the
pipeline check requires layout buffers (sizes slot included) + vertex buffers <= 31.
