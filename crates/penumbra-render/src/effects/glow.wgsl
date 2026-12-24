// The default edge glow.
fn effect(px: vec2<f32>) -> vec4<f32> {
  let a = glow_falloff(edge_distance(px));
  return vec4<f32>(palette_at(px) * a, a);
}
