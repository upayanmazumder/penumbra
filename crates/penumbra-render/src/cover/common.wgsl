// Shared cover bindings and helpers.

struct Cover {
  resolution: vec2<f32>,
  box_origin: vec2<f32>,
  box_size: vec2<f32>,
  image_size: vec2<f32>,
  time: f32,
  beat: f32,
  mip_count: f32,
  pad: f32,
  // The palette in linear RGB. The idle scene paints it.
  primary: vec4<f32>,
  secondary: vec4<f32>,
};

@group(0) @binding(0) var<uniform> c: Cover;
@group(0) @binding(1) var art: texture_2d<f32>;
@group(0) @binding(2) var art_sampler: sampler;
@group(0) @binding(3) var glyphs: texture_2d<f32>;

@vertex
fn cover_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn box_uv(px: vec2<f32>) -> vec2<f32> {
  return (px - c.box_origin) / c.box_size;
}

fn in_box(uv: vec2<f32>) -> bool {
  return all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
}

// Samples the art at `uv` with a mip level that matches a footprint of `footprint` screen px.
fn art_at(uv: vec2<f32>, footprint: f32) -> vec3<f32> {
  let texels = footprint * c.image_size.x / max(c.box_size.x, 1.0);
  let lod = clamp(log2(max(texels, 1.0)), 0.0, c.mip_count - 1.0);
  return textureSampleLevel(art, art_sampler, uv, lod).rgb;
}

fn luminance(rgb: vec3<f32>) -> f32 {
  return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Perceptual lightness in 0..1 from linear RGB.
fn lightness(rgb: vec3<f32>) -> f32 {
  return pow(clamp(luminance(rgb), 0.0, 1.0), 1.0 / 2.2);
}

// A dark background tinted with the average art color.
fn background() -> vec3<f32> {
  let avg = textureSampleLevel(art, art_sampler, vec2<f32>(0.5), c.mip_count).rgb;
  return avg * 0.06 + vec3<f32>(0.004);
}

fn hash2(v: vec2<f32>) -> vec2<f32> {
  let a = fract(sin(dot(v, vec2<f32>(12.9898, 78.233))) * 43758.5453);
  let b = fract(sin(dot(v, vec2<f32>(39.3468, 11.135))) * 24634.6345);
  return vec2<f32>(a, b);
}
