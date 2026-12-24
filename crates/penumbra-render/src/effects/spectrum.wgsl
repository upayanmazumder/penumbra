// Bars along every edge. Each bar height follows one spectrum band.
fn effect(px: vec2<f32>) -> vec4<f32> {
  let res = p.resolution;
  let dl = px.x;
  let dr = res.x - px.x;
  let dt = px.y;
  let db = res.y - px.y;
  let d = min(min(dl, dr), min(dt, db));
  var along = 0.0;
  if (d == dt || d == db) {
    along = px.x / max(res.x, 1.0);
  } else {
    along = px.y / max(res.y, 1.0);
  }
  // Mirror so that low bands sit at both ends of each edge.
  let m = 1.0 - abs(along * 2.0 - 1.0);
  let slot = m * 31.999;
  let i = u32(floor(slot));
  let gap = fract(slot);
  let h = p.thickness + p.spread * band(i) * (1.0 + 0.6 * p.beat);
  let bar = (1.0 - smoothstep(h - 1.0, h, d)) * step(0.15, gap) * step(gap, 0.85);
  let a = max(bar, glow_falloff(edge_distance(px)) * 0.35);
  return vec4<f32>(palette_at(px) * a, a);
}
