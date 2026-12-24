//! The `effects` commands.

use std::path::Path;

use penumbra_ipc::{EffectInfo, EffectSource, Penumbra1Proxy};

use crate::error::{Exit, Failure};
use crate::output;

/// Prints each effect name and its source.
pub(crate) async fn list(proxy: &Penumbra1Proxy<'_>) -> Result<(), Failure> {
    let effects = proxy.list_effects().await?;
    let width = effects
        .iter()
        .map(|(name, _)| name.len())
        .max()
        .unwrap_or(0);
    for effect in effects.into_iter().map(EffectInfo::from) {
        let source = match effect.source {
            EffectSource::Builtin => "builtin".to_owned(),
            EffectSource::File(path) => path.display().to_string(),
        };
        if !output::line(&format!("{:width$}  {source}", effect.name))? {
            break;
        }
    }
    Ok(())
}

/// Validates an effect file with naga. Errors print as `file:line:col: message`.
pub(crate) fn check(path: &Path) -> Result<(), Failure> {
    let code = std::fs::read_to_string(path)
        .map_err(|err| Failure::invalid(format!("{}: {err}", path.display())))?;
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    penumbra_render::check_effect(&name, &code)
        .map_err(|err| Failure::raw(Exit::Invalid, with_path(&err.to_string(), &name, path)))?;
    output::line(&format!("{}: ok", path.display()))?;
    Ok(())
}

/// Replaces the `<name>.wgsl` that the renderer reports with the path the user gave.
fn with_path(message: &str, name: &str, path: &Path) -> String {
    match message.strip_prefix(&format!("{name}.wgsl")) {
        Some(rest) => format!("{}{rest}", path.display()),
        None => message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("a.wgsl:2:5: bad", "a", "effects/a.wgsl", "effects/a.wgsl:2:5: bad")]
    #[case("<prelude>:1:1: bad", "a", "a.wgsl", "<prelude>:1:1: bad")]
    #[case(
        "a.wgsl: the uniform block",
        "a",
        "/x/a.wgsl",
        "/x/a.wgsl: the uniform block"
    )]
    fn rewrites_the_file(
        #[case] message: &str,
        #[case] name: &str,
        #[case] path: &str,
        #[case] expected: &str,
    ) {
        assert_eq!(with_path(message, name, Path::new(path)), expected);
    }
}
