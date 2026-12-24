//! XDG paths.
//!
//! Each `*_with` function reads the environment only through the given reader. The wrappers
//! without the suffix read the process environment with [`std::env::var_os`].

use std::ffi::OsString;
use std::path::PathBuf;

/// Reads one environment variable.
pub type EnvReader<'a> = &'a dyn Fn(&str) -> Option<OsString>;

const APP: &str = "penumbra";
const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";

/// An error from finding a directory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// `$HOME` is unset, empty or relative.
    #[error("HOME is not set")]
    NoHome,
    /// `$XDG_RUNTIME_DIR` is unset, empty or relative.
    #[error("XDG_RUNTIME_DIR is not set")]
    NoRuntimeDir,
}

/// Returns the variable as an absolute path. The XDG spec ignores empty and relative values.
fn absolute(env: EnvReader<'_>, name: &str) -> Option<PathBuf> {
    env(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn xdg_home(env: EnvReader<'_>, var: &str, fallback: &str) -> Result<PathBuf, PathError> {
    let base = match absolute(env, var) {
        Some(base) => base,
        None => absolute(env, "HOME")
            .ok_or(PathError::NoHome)?
            .join(fallback),
    };
    Ok(base.join(APP))
}

/// `$XDG_CONFIG_HOME/penumbra`, else `$HOME/.config/penumbra`.
pub fn config_dir_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    xdg_home(env, "XDG_CONFIG_HOME", ".config")
}

/// `config.toml` under [`config_dir_with`].
pub fn config_file_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    Ok(config_dir_with(env)?.join("config.toml"))
}

/// `effects` under [`config_dir_with`].
pub fn effects_dir_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    Ok(config_dir_with(env)?.join("effects"))
}

/// `plugins` under [`config_dir_with`].
pub fn plugins_dir_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    Ok(config_dir_with(env)?.join("plugins"))
}

/// `hooks` under [`config_dir_with`].
pub fn hooks_dir_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    Ok(config_dir_with(env)?.join("hooks"))
}

/// `$XDG_CACHE_HOME/penumbra`, else `$HOME/.cache/penumbra`.
pub fn cache_dir_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    xdg_home(env, "XDG_CACHE_HOME", ".cache")
}

/// `$XDG_RUNTIME_DIR/penumbra`.
pub fn runtime_dir_with(env: EnvReader<'_>) -> Result<PathBuf, PathError> {
    absolute(env, "XDG_RUNTIME_DIR")
        .map(|base| base.join(APP))
        .ok_or(PathError::NoRuntimeDir)
}

/// Each `$XDG_DATA_DIRS` entry plus `penumbra`, in order.
///
/// The default is `/usr/local/share:/usr/share`. Empty and relative entries are skipped.
pub fn data_dirs_with(env: EnvReader<'_>) -> Vec<PathBuf> {
    let value = env("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OsString::from(DEFAULT_DATA_DIRS));
    std::env::split_paths(&value)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(APP))
        .collect()
}

fn process_env(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

/// [`config_dir_with`] over the process environment.
pub fn config_dir() -> Result<PathBuf, PathError> {
    config_dir_with(&process_env)
}

/// [`config_file_with`] over the process environment.
pub fn config_file() -> Result<PathBuf, PathError> {
    config_file_with(&process_env)
}

/// [`effects_dir_with`] over the process environment.
pub fn effects_dir() -> Result<PathBuf, PathError> {
    effects_dir_with(&process_env)
}

/// [`plugins_dir_with`] over the process environment.
pub fn plugins_dir() -> Result<PathBuf, PathError> {
    plugins_dir_with(&process_env)
}

/// [`hooks_dir_with`] over the process environment.
pub fn hooks_dir() -> Result<PathBuf, PathError> {
    hooks_dir_with(&process_env)
}

/// [`cache_dir_with`] over the process environment.
pub fn cache_dir() -> Result<PathBuf, PathError> {
    cache_dir_with(&process_env)
}

/// [`runtime_dir_with`] over the process environment.
pub fn runtime_dir() -> Result<PathBuf, PathError> {
    runtime_dir_with(&process_env)
}

/// [`data_dirs_with`] over the process environment.
pub fn data_dirs() -> Vec<PathBuf> {
    data_dirs_with(&process_env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::collections::HashMap;

    fn env_of(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn config_prefers_xdg() {
        let env = env_of(&[("XDG_CONFIG_HOME", "/x/cfg"), ("HOME", "/home/u")]);
        assert_eq!(config_dir_with(&env), Ok(PathBuf::from("/x/cfg/penumbra")));
        assert_eq!(
            config_file_with(&env),
            Ok(PathBuf::from("/x/cfg/penumbra/config.toml"))
        );
        assert_eq!(
            effects_dir_with(&env),
            Ok(PathBuf::from("/x/cfg/penumbra/effects"))
        );
        assert_eq!(
            plugins_dir_with(&env),
            Ok(PathBuf::from("/x/cfg/penumbra/plugins"))
        );
        assert_eq!(
            hooks_dir_with(&env),
            Ok(PathBuf::from("/x/cfg/penumbra/hooks"))
        );
    }

    #[rstest]
    #[case(&[("HOME", "/home/u")])]
    #[case(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "")])]
    #[case(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "relative/cfg")])]
    fn config_falls_back_to_home(#[case] vars: &[(&str, &str)]) {
        let env = env_of(vars);
        assert_eq!(
            config_dir_with(&env),
            Ok(PathBuf::from("/home/u/.config/penumbra"))
        );
    }

    #[test]
    fn config_without_home_fails() {
        assert_eq!(config_dir_with(&env_of(&[])), Err(PathError::NoHome));
    }

    #[test]
    fn cache_dir_paths() {
        let env = env_of(&[("XDG_CACHE_HOME", "/c"), ("HOME", "/home/u")]);
        assert_eq!(cache_dir_with(&env), Ok(PathBuf::from("/c/penumbra")));
        let env = env_of(&[("HOME", "/home/u")]);
        assert_eq!(
            cache_dir_with(&env),
            Ok(PathBuf::from("/home/u/.cache/penumbra"))
        );
    }

    #[test]
    fn runtime_dir_needs_the_variable() {
        let env = env_of(&[("XDG_RUNTIME_DIR", "/run/user/1000")]);
        assert_eq!(
            runtime_dir_with(&env),
            Ok(PathBuf::from("/run/user/1000/penumbra"))
        );
        let env = env_of(&[("HOME", "/home/u")]);
        assert_eq!(runtime_dir_with(&env), Err(PathError::NoRuntimeDir));
    }

    #[rstest]
    #[case(&[], &["/usr/local/share/penumbra", "/usr/share/penumbra"])]
    #[case(&[("XDG_DATA_DIRS", "")], &["/usr/local/share/penumbra", "/usr/share/penumbra"])]
    #[case(&[("XDG_DATA_DIRS", "/a:/b/c")], &["/a/penumbra", "/b/c/penumbra"])]
    #[case(&[("XDG_DATA_DIRS", "/a::rel:/b")], &["/a/penumbra", "/b/penumbra"])]
    fn data_dirs_entries(#[case] vars: &[(&str, &str)], #[case] expected: &[&str]) {
        let expected: Vec<PathBuf> = expected.iter().map(PathBuf::from).collect();
        assert_eq!(data_dirs_with(&env_of(vars)), expected);
    }
}
