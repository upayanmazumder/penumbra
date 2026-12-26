# Effects

## Uniform block

The block is std140-compatible and 240 bytes. It binds at `@group(0) @binding(0)`.

```wgsl
struct Penumbra {
  resolution: vec2<f32>,      // output size in physical px
  origin: vec2<f32>,          // this strip's top-left in output px
  time: f32,                  // seconds since daemon start
  beat: f32,                  // 0..1 after motion mapping
  level: f32,                 // 0..1
  opacity: f32,               // 0..1 fade
  thickness: f32,
  spread: f32,
  corner_radius: f32,
  brightness: f32,
  color_a: vec4<f32>,         // linear rgb, a = 1
  color_b: vec4<f32>,
  flash: vec4<f32>,           // linear rgb × intensity, a = intensity
  params: vec4<f32>,          // x = gradient (0 solid, 1 gradient), y = gradient_speed, z, w reserved = 0
  spectrum: array<vec4<f32>, 8>, // 32 bands, low to high
};
```

Rust `EffectUniforms` uses the same order: `[f32; 2]` ×2, 8 × `f32`, `[f32; 4]` ×4, `[[f32; 4]; 8]`.

## User effect files

A file `effects/<name>.wgsl` defines only `fn effect(px: vec2<f32>) -> vec4<f32>`. It returns premultiplied linear RGBA. `px` is the pixel position in output px.

## Prelude

- `var<uniform> p: Penumbra`
- `fn edge_distance(px: vec2<f32>) -> f32`: distance inward from the rounded screen border, 0 at the border.
- `fn glow_falloff(d: f32) -> f32`: 1 inside `thickness`, then a smooth fall to 0 at `thickness + spread`, scaled by `1 + 0.6 * beat`.
- `fn edge_mask(px: vec2<f32>) -> f32`: 1 inside the rounded screen border, 0 outside it, with 1 px of antialiasing.
- `fn palette_at(px: vec2<f32>) -> vec3<f32>`: solid `color_a`, or a gradient that rotates around the screen center by `time * gradient_speed`.
- `fn band(i: u32) -> f32`

## Postlude

The postlude multiplies by `opacity` and `brightness`, adds `flash.rgb * glow_falloff(edge_distance(px))`, clamps, and multiplies by `edge_mask(px)`.

The built-in `glow` draws a ribbon on the border with a bloom and a haze inward. The ribbon width flows along the border between 0.4 and 4 times `thickness`. The haze ends at `thickness + spread`. The beat widens the ribbon and brightens the haze.

## Built-ins and errors

The built-ins `glow`, `spectrum` and `breathe` use the same contract. `spectrum` draws bars along all edges with height by `band`. Shader validation errors report `file:line:col`.
