// The cover at 92 % of the short side over a blurred, darkened, slowly zooming backdrop.

@fragment
fn cover_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let px = frag.xy;
  let uv = box_uv(px);
  if (in_box(uv)) {
    return vec4<f32>(art_at(uv, 1.0), 1.0);
  }
  // Zoom from 1.00 to 1.04 and back over 20 s.
  let zoom = 1.02 - 0.02 * cos(6.2831853 * c.time / 20.0);
  let fit = max(c.resolution.x / c.image_size.x, c.resolution.y / c.image_size.y);
  let bg_uv = (px - c.resolution * 0.5) / (zoom * fit * c.image_size) + vec2<f32>(0.5);
  // A 5×5 tent blur on a mip about 24 texels wide.
  let lod = clamp(log2(max(c.image_size.x / 24.0, 1.0)), 0.0, c.mip_count - 1.0);
  let texel = exp2(lod) / c.image_size;
  var acc = vec3<f32>(0.0);
  var total = 0.0;
  for (var y = -2; y <= 2; y++) {
    for (var x = -2; x <= 2; x++) {
      let w = f32(3 - abs(x)) * f32(3 - abs(y));
      let o = vec2<f32>(f32(x), f32(y)) * texel;
      acc += textureSampleLevel(art, art_sampler, bg_uv + o, lod).rgb * w;
      total += w;
    }
  }
  return vec4<f32>(acc / total * 0.3, 1.0);
}
