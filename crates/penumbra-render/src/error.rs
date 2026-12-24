//! Errors from the renderer.

use std::path::PathBuf;

/// An error from the GPU renderer.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// No GPU adapter matched the request.
    #[error("no GPU adapter: {0}")]
    NoAdapter(String),
    /// The adapter refused to create a device.
    #[error("cannot create a GPU device: {0}")]
    Device(String),
    /// The surface supports neither premultiplied nor postmultiplied alpha.
    #[error("the surface has no premultiplied or postmultiplied alpha mode")]
    NoAlpha,
    /// The surface offers no texture format.
    #[error("the surface offers no texture format")]
    NoFormat,
    /// The surface cannot give a frame.
    #[error("the surface cannot give a frame: {0}")]
    Surface(String),
    /// A shader failed to parse or validate. `line` and `col` are 1-based in the named file.
    #[error("{file}:{line}:{col}: {message}")]
    Shader {
        file: String,
        line: u32,
        col: u32,
        message: String,
    },
    /// The shader has no `Penumbra` uniform block of the right size.
    #[error("{file}: the uniform block is {size} bytes, expected 240")]
    UniformSize { file: String, size: u32 },
    /// A user effect file has the name of a built-in effect.
    #[error("{file}: the name {name:?} belongs to a built-in effect")]
    Shadowed { file: String, name: String },
    /// A user effect file name does not match `^[a-z0-9][a-z0-9_-]{{0,63}}$`.
    #[error("{file}: the file name is not a valid effect name")]
    BadName { file: String },
    /// No effect has this name.
    #[error("unknown effect {0:?}")]
    UnknownEffect(String),
    /// The width or height is 0 or above the device limit.
    #[error("invalid size {width}x{height}")]
    Size { width: u32, height: u32 },
    /// The GPU reported an error.
    #[error("GPU error: {0}")]
    Gpu(String),
    /// Text layout failed.
    #[error("text error: {0}")]
    Text(String),
    /// A file could not be read.
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}
