// 8×16 px cells. Each cell shows a glyph from the ramp " .:-=+*#%@" in the cell color.

const CELL: vec2<f32> = vec2<f32>(8.0, 16.0);
const RAMP: f32 = 10.0;

@fragment
fn cover_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let px = frag.xy;
  let bg = background();
  if (!in_box(box_uv(px))) {
    return vec4<f32>(bg, 1.0);
  }
  let local = px - c.box_origin;
  let cell = floor(local / CELL);
  let center = (cell + vec2<f32>(0.5)) * CELL;
  let color = art_at(center / c.box_size, CELL.x);
  let glyph = u32(min(floor(lightness(color) * RAMP), RAMP - 1.0));
  let inner = local - cell * CELL;
  let gx = u32(inner.x);
  let gy = u32(inner.y * 0.5);
  let bit = textureLoad(glyphs, vec2<u32>(glyph * 8u + min(gx, 7u), min(gy, 7u)), 0).r;
  let ink = color / max(max(color.r, max(color.g, color.b)), 0.25);
  return vec4<f32>(mix(bg, ink, bit), 1.0);
}
