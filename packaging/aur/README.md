# AUR packages

| Package | Source | Update |
|---|---|---|
| `penumbra` | Source archive of the release tag | The release workflow |
| `penumbra-bin` | Release archives for `x86_64` and `aarch64` | The release workflow |
| `penumbra-git` | The `main` branch | By hand, only when its PKGBUILD changes |

The release workflow publishes the first two packages when the `AUR_SSH_PRIVATE_KEY` repository secret exists.

## Test a package

Build in a clean chroot. The `devtools` package provides `pkgctl`.

```sh
cd packaging/aur/penumbra-git
pkgctl build
namcap PKGBUILD ./*.pkg.tar.zst
```

## Publish `penumbra-git`

1. Add an SSH public key to your AUR account.
2. Add your email address to the `Maintainer` line. The address becomes public.
3. Clone the empty AUR repository.

   ```sh
   git clone ssh://aur@aur.archlinux.org/penumbra-git.git
   ```

4. Copy `packaging/aur/penumbra-git/PKGBUILD` into the clone.
5. Create the metadata file in the clone.

   ```sh
   makepkg --printsrcinfo > .SRCINFO
   ```

6. Commit `PKGBUILD` and `.SRCINFO`. Push to the `master` branch.
