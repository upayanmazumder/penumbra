// A halftone grid with 10 px cells. The dot radius follows luminance and swells with the beat.

const CELL: f32 = 10.0;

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
  let color = art_at(center / c.box_size, CELL);
  let r = 0.5 * CELL * lightness(color) * (1.0 + 0.15 * c.beat);
  let d = distance(local, center);
  let a = 1.0 - smoothstep(r - 0.75, r + 0.75, d);
  return vec4<f32>(mix(bg, color, a), 1.0);
}
