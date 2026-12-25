//! Effect sources, validation and the effect registry. See `docs/spec/effects.md`.

use std::collections::BTreeMap;
use std::path::Path;

use penumbra_core::config::is_valid_effect_name;

use crate::{Gpu, RenderError};

pub(crate) const PRELUDE: &str = include_str!("effects/prelude.wgsl");
pub(crate) const POSTLUDE: &str = include_str!("effects/postlude.wgsl");

/// The built-in effects as `(name, user code)`.
pub const BUILTIN_EFFECTS: [(&str, &str); 3] = [
    ("glow", include_str!("effects/glow.wgsl")),
    ("spectrum", include_str!("effects/spectrum.wgsl")),
    ("breathe", include_str!("effects/breathe.wgsl")),
];

/// The vertex entry point of every effect.
pub(crate) const VERTEX_ENTRY: &str = "penumbra_vs";
/// The fragment entry point of every effect.
pub(crate) const FRAGMENT_ENTRY: &str = "penumbra_fs";
/// The override constant that turns premultiplied output into straight alpha.
pub(crate) const UNPREMULTIPLY: &str = "PENUMBRA_UNPREMULTIPLY";
/// The size of the `Penumbra` uniform block in bytes.
pub const UNIFORM_SIZE: u32 = 240;

/// A validated effect source.
#[derive(Debug, Clone)]
pub(crate) struct EffectSource {
    pub(crate) source: String,
    pub(crate) uniform_size: u32,
}

/// Joins the prelude, the user code and the postlude.
pub(crate) fn assemble(code: &str) -> String {
    let mut source = String::with_capacity(PRELUDE.len() + code.len() + POSTLUDE.len() + 1);
    source.push_str(PRELUDE);
    source.push_str(code);
    if !code.ends_with('\n') {
        source.push('\n');
    }
    source.push_str(POSTLUDE);
    source
}

/// The function that every user effect defines.
const EFFECT_SIGNATURE: &str = "fn effect(px: vec2<f32>) -> vec4<f32>";

fn line_count(text: &str) -> u32 {
    let lines = text.lines().count();
    u32::try_from(lines).unwrap_or(u32::MAX)
}

/// The part of the assembled source that holds a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Prelude,
    /// The line in the user code, 1-based.
    User(u32),
    Postlude,
}

/// Finds the part that holds a 1-based line of the assembled source.
fn map_line(code: &str, line: u32) -> Part {
    let prelude = line_count(PRELUDE);
    let user = line_count(code);
    if line <= prelude {
        Part::Prelude
    } else if line <= prelude + user {
        Part::User(line - prelude)
    } else {
        Part::Postlude
    }
}

fn shader_error(
    file: &str,
    code: &str,
    loc: Option<naga::SourceLocation>,
    message: String,
) -> RenderError {
    let part = loc.map(|loc| (map_line(code, loc.line_number), loc.line_position));
    let (line, col, message) = match part {
        Some((Part::User(line), col)) => (line, col, message),
        Some((Part::Prelude, _)) => (1, 1, outside_message(code, message, "prelude")),
        Some((Part::Postlude, _)) | None => (1, 1, outside_message(code, message, "postlude")),
    };
    RenderError::Shader {
        file: file.to_owned(),
        line,
        col,
        message,
    }
}

/// Explains an error outside the user code. A missing or wrong `fn effect` gives a clear
/// message. Other errors keep the naga message and name the part.
fn outside_message(code: &str, message: String, part: &str) -> String {
    effect_problem(code).unwrap_or_else(|| format!("{message} (in the {part})"))
}

/// Returns a message when the user code has no `fn effect` with the right signature.
///
/// Returns `None` when the prelude and the user code do not parse alone.
fn effect_problem(code: &str) -> Option<String> {
    let mut head = String::with_capacity(PRELUDE.len() + code.len());
    head.push_str(PRELUDE);
    head.push_str(code);
    let module = naga::front::wgsl::parse_str(&head).ok()?;
    let Some((_, function)) = module
        .functions
        .iter()
        .find(|(_, function)| function.name.as_deref() == Some("effect"))
    else {
        return Some(format!("missing {EFFECT_SIGNATURE}"));
    };
    let is_vector = |ty: naga::Handle<naga::Type>, size: naga::VectorSize| {
        matches!(
            module.types[ty].inner,
            naga::TypeInner::Vector { size: s, scalar } if s == size && scalar == naga::Scalar::F32
        )
    };
    let arguments = function.arguments.len() == 1
        && function
            .arguments
            .first()
            .is_some_and(|arg| is_vector(arg.ty, naga::VectorSize::Bi));
    let result = function
        .result
        .as_ref()
        .is_some_and(|result| is_vector(result.ty, naga::VectorSize::Quad));
    (!(arguments && result)).then(|| format!("fn effect is not {EFFECT_SIGNATURE}"))
}

fn error_chain(err: &dyn std::error::Error) -> String {
    let mut message = err.to_string();
    let mut next = err.source();
    while let Some(cause) = next {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        next = cause.source();
    }
    message
}

/// Parses and validates one effect. `name` is the effect name without `.wgsl`.
///
/// Errors carry the file, line and column in the user code.
pub fn check_effect(name: &str, code: &str) -> Result<(), RenderError> {
    validate(name, code).map(|_| ())
}

pub(crate) fn validate(name: &str, code: &str) -> Result<EffectSource, RenderError> {
    let file = format!("{name}.wgsl");
    let source = assemble(code);
    let module = naga::front::wgsl::parse_str(&source).map_err(|err| {
        shader_error(&file, code, err.location(&source), err.message().to_owned())
    })?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    );
    validator.validate(&module).map_err(|err| {
        let message = error_chain(err.as_inner());
        // The last span is the most specific one.
        let loc = err.spans().last().map(|(span, _)| span.location(&source));
        shader_error(&file, code, loc, message)
    })?;
    let uniform_size = reflect_uniform_size(&module);
    if uniform_size != UNIFORM_SIZE {
        return Err(RenderError::UniformSize {
            file,
            size: uniform_size,
        });
    }
    Ok(EffectSource {
        source,
        uniform_size,
    })
}

/// Returns the size of the uniform block at `@group(0) @binding(0)`, or 0 when it is missing.
fn reflect_uniform_size(module: &naga::Module) -> u32 {
    module
        .global_variables
        .iter()
        .find(|(_, var)| {
            var.space == naga::AddressSpace::Uniform
                && var
                    .binding
                    .as_ref()
                    .is_some_and(|b| b.group == 0 && b.binding == 0)
        })
        .map(|(_, var)| module.types[var.ty].inner.size(module.to_ctx()))
        .unwrap_or(0)
}

/// A compiled effect.
#[derive(Debug)]
pub(crate) struct Effect {
    pub(crate) module: wgpu::ShaderModule,
    pub(crate) uniform_size: u32,
    pub(crate) builtin: bool,
}

/// The effects that a target can draw: the built-ins plus valid user files.
#[derive(Debug)]
pub struct EffectRegistry {
    effects: BTreeMap<String, Effect>,
}

impl EffectRegistry {
    /// Compiles the built-in effects `glow`, `spectrum` and `breathe`.
    pub fn new(gpu: &Gpu) -> Result<Self, RenderError> {
        let mut registry = Self {
            effects: BTreeMap::new(),
        };
        for (name, code) in BUILTIN_EFFECTS {
            let source = validate(name, code)?;
            registry.insert(gpu, name, &source, true)?;
        }
        Ok(registry)
    }

    /// Compiles the built-ins and every `*.wgsl` file in `dir`.
    ///
    /// Returns the registry and the user files that failed, as `(name, error)`. A missing
    /// directory gives no user effects and no error.
    pub fn with_user_dir(
        gpu: &Gpu,
        dir: &Path,
    ) -> Result<(Self, Vec<(String, RenderError)>), RenderError> {
        let mut registry = Self::new(gpu)?;
        let failed = registry.load_dir(gpu, dir);
        Ok((registry, failed))
    }

    /// Adds every `*.wgsl` file in `dir` in name order. Invalid files are skipped and returned.
    pub fn load_dir(&mut self, gpu: &Gpu, dir: &Path) -> Vec<(String, RenderError)> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(source) => {
                return vec![(
                    dir.display().to_string(),
                    RenderError::Io {
                        path: dir.to_path_buf(),
                        source,
                    },
                )];
            }
        };
        let mut paths: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "wgsl"))
            .collect();
        paths.sort();
        let mut failed = Vec::new();
        for path in paths {
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Err(err) = self.load_file(gpu, &name, &path) {
                failed.push((name, err));
            }
        }
        failed
    }

    fn load_file(&mut self, gpu: &Gpu, name: &str, path: &Path) -> Result<(), RenderError> {
        let code = std::fs::read_to_string(path).map_err(|source| RenderError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        self.load_user(gpu, name, &code)
    }

    /// Adds one user effect from its code. The code defines `fn effect(px: vec2<f32>) -> vec4<f32>`.
    pub fn load_user(&mut self, gpu: &Gpu, name: &str, code: &str) -> Result<(), RenderError> {
        let file = format!("{name}.wgsl");
        if !is_valid_effect_name(name) {
            return Err(RenderError::BadName { file });
        }
        if self.effects.get(name).is_some_and(|effect| effect.builtin) {
            return Err(RenderError::Shadowed {
                file,
                name: name.to_owned(),
            });
        }
        let source = validate(name, code)?;
        self.insert(gpu, name, &source, false)
    }

    fn insert(
        &mut self,
        gpu: &Gpu,
        name: &str,
        source: &EffectSource,
        builtin: bool,
    ) -> Result<(), RenderError> {
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl(source.source.as_str().into()),
            });
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(RenderError::Shader {
                file: format!("{name}.wgsl"),
                line: 1,
                col: 1,
                message: err.to_string(),
            });
        }
        self.effects.insert(
            name.to_owned(),
            Effect {
                module,
                uniform_size: source.uniform_size,
                builtin,
            },
        );
        Ok(())
    }

    /// Returns the effect names in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.effects.keys().map(String::as_str)
    }

    /// Returns true when an effect has this name.
    pub fn contains(&self, name: &str) -> bool {
        self.effects.contains_key(name)
    }

    /// Returns the uniform block size that naga reflected for the effect.
    pub fn uniform_size(&self, name: &str) -> Option<u32> {
        self.effects.get(name).map(|effect| effect.uniform_size)
    }

    pub(crate) fn get(&self, name: &str) -> Result<&Effect, RenderError> {
        self.effects
            .get(name)
            .ok_or_else(|| RenderError::UnknownEffect(name.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn builtins_validate_with_240_byte_uniforms() {
        for (name, code) in BUILTIN_EFFECTS {
            let source = validate(name, code).unwrap();
            assert_eq!(source.uniform_size, 240, "{name}");
        }
    }

    #[test]
    fn syntax_error_reports_user_line() {
        let code =
            "fn effect(px: vec2<f32>) -> vec4<f32> {\n  let a = ;\n  return vec4<f32>(0.0);\n}\n";
        let err = check_effect("broken", code).unwrap_err();
        match err {
            RenderError::Shader {
                file, line, col, ..
            } => {
                assert_eq!(file, "broken.wgsl");
                assert_eq!(line, 2);
                assert!(col > 1, "col {col}");
            }
            other => panic!("unexpected error {other}"),
        }
    }

    #[test]
    fn type_error_reports_user_line() {
        let code = "fn effect(px: vec2<f32>) -> vec4<f32> {\n  let a: f32 = px;\n  return vec4<f32>(a);\n}";
        let err = check_effect("typed", code).unwrap_err();
        let text = err.to_string();
        assert!(text.starts_with("typed.wgsl:2:"), "{text}");
    }

    #[test]
    fn validation_error_points_into_user_code() {
        let code = "fn effect(px: vec2<f32>) -> vec4<f32> {\n  return px;\n}";
        let text = check_effect("ret", code).unwrap_err().to_string();
        assert!(text.starts_with("ret.wgsl:1:11:"), "{text}");
    }

    #[rstest]
    #[case::empty_file("")]
    #[case::only_a_comment("// nothing here\n")]
    #[case::other_function(
        "fn other(px: vec2<f32>) -> vec4<f32> {\n  return vec4<f32>(px, 0.0, 1.0);\n}\n"
    )]
    fn missing_effect_is_reported_at_the_user_file_start(#[case] code: &str) {
        let text = check_effect("user", code).unwrap_err().to_string();
        assert_eq!(
            text,
            "user.wgsl:1:1: missing fn effect(px: vec2<f32>) -> vec4<f32>"
        );
    }

    #[rstest]
    #[case::returns_vec3(
        "fn effect(px: vec2<f32>) -> vec3<f32> {\n  return vec3<f32>(px, 0.0);\n}\n"
    )]
    #[case::no_argument("fn effect() -> vec4<f32> {\n  return vec4<f32>(1.0);\n}\n")]
    fn wrong_effect_signature_is_reported_at_the_user_file_start(#[case] code: &str) {
        let text = check_effect("user", code).unwrap_err().to_string();
        assert_eq!(
            text,
            "user.wgsl:1:1: fn effect is not fn effect(px: vec2<f32>) -> vec4<f32>"
        );
    }

    #[test]
    fn no_error_names_the_prelude_or_postlude_file() {
        let code = "fn edge_distance(px: vec2<f32>) -> f32 {\n  return 0.0;\n}\n";
        let err = check_effect("clash", code).unwrap_err();
        match err {
            RenderError::Shader { file, .. } => assert_eq!(file, "clash.wgsl"),
            other => panic!("unexpected error {other}"),
        }
    }

    #[rstest]
    #[case(1, Part::Prelude)]
    #[case(line_count(PRELUDE), Part::Prelude)]
    #[case(line_count(PRELUDE) + 1, Part::User(1))]
    #[case(line_count(PRELUDE) + 2, Part::User(2))]
    #[case(line_count(PRELUDE) + 3, Part::Postlude)]
    fn lines_map_to_their_part(#[case] line: u32, #[case] part: Part) {
        assert_eq!(map_line("a\nb\n", line), part);
    }

    #[test]
    fn prelude_ends_with_newline() {
        assert!(PRELUDE.ends_with('\n'));
    }
}
