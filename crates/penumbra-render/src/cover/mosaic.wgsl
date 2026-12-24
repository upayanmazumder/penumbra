// 16 px square tiles. Each tile jitters by up to 2 px with the beat.

const TILE: f32 = 16.0;

@fragment
fn cover_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let px = frag.xy;
  let bg = background();
  if (!in_box(box_uv(px))) {
    return vec4<f32>(bg, 1.0);
  }
  let local = px - c.box_origin;
  let tile = floor(local / TILE);
  let offset = (hash2(tile) * 2.0 - vec2<f32>(1.0)) * 2.0 * c.beat;
  let inner = local - tile * TILE - offset;
  if (any(inner < vec2<f32>(1.0)) || any(inner > vec2<f32>(TILE - 1.0))) {
    return vec4<f32>(bg, 1.0);
  }
  let color = art_at((tile + vec2<f32>(0.5)) * TILE / c.box_size, TILE);
  return vec4<f32>(color, 1.0);
}
