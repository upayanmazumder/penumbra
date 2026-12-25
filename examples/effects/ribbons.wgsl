// Moving ribbons along the screen edge. Copy this file to ~/.config/penumbra/effects/.
fn effect(px: vec2<f32>) -> vec4<f32> {
  let d = edge_distance(px);
  let wave = 0.5 + 0.5 * sin(d * 0.35 - p.time * 2.0 + p.level * 6.0);
  let a = glow_falloff(d) * (0.55 + 0.45 * wave);
  return vec4<f32>(palette_at(px) * a, a);
}
