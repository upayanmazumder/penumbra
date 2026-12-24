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

fn line_count(text: &str) -> u32 {
    let lines = text.lines().count();
    u32::try_from(lines).unwrap_or(u32::MAX)
}

/// Maps a 1-based line in the assembled source to `(file, line)`.
fn map_line(file: &str, code: &str, line: u32) -> (String, u32) {
    let prelude = line_count(PRELUDE);
    let user = line_count(code);
    if line <= prelude {
        ("<prelude>".to_owned(), line)
    } else if line <= prelude + user {
        (file.to_owned(), line - prelude)
    } else {
        ("<postlude>".to_owned(), line - prelude - user)
    }
}

fn shader_error(
    file: &str,
    code: &str,
    loc: Option<naga::SourceLocation>,
    message: String,
) -> RenderError {
    let (file, line, col) = match loc {
        Some(loc) => {
            let (file, line) = map_line(file, code, loc.line_number);
            (file, line, loc.line_position)
        }
        None => (file.to_owned(), 1, 1),
    };
    RenderError::Shader {
        file,
        line,
        col,
        message,
    }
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

    #[test]
    fn missing_effect_function_is_an_error() {
        let err = check_effect("empty", "").unwrap_err();
        assert!(matches!(err, RenderError::Shader { .. }), "{err}");
    }

    #[test]
    fn prelude_ends_with_newline() {
        assert!(PRELUDE.ends_with('\n'));
    }
}
