# Installation

Palomar release binaries are available for macOS, Linux and Windows on x86-64 and
ARM64. Linux archives use musl. No Rust toolchain is needed.

## Homebrew

```sh
brew install alphnology/tap/palomar
```

For container installation, see [Containers](containers.md).

## Release archives

Download a matching archive and its `.sha256` from
[GitHub Releases](https://github.com/alphnology/palomar/releases/latest), verify the
checksum, extract the archive, and put `palomar` (`palomar.exe` on Windows) on `PATH`.
Release binaries include the portal and simulator.

## Install scripts

The scripts download the latest stable release from `alphnology/palomar`. They detect
Intel/AMD x86-64 or ARM64, verify the archive against its published SHA-256 checksum,
and install only the executable. Rerun to upgrade; pass a version to pin or downgrade.
Verification or download errors leave an existing installation unchanged. Neither
script starts Palomar or changes your configuration, user PATH or shell profiles.

### macOS and Linux

Requires `curl`, `tar`, and `sha256sum` (Linux) or `shasum` (macOS). The default
installation directory is `$HOME/.local/bin`; no `sudo` is needed.

Download and review the script, then run it:

```sh
curl -fsSL https://raw.githubusercontent.com/alphnology/palomar/main/scripts/install.sh -o install-palomar.sh
less install-palomar.sh
sh install-palomar.sh
export PATH="$HOME/.local/bin:$PATH"
palomar --version
```

Pin a release and change the destination:

```sh
sh install-palomar.sh --version X.Y.Z --install-dir "$HOME/bin"
```

`--arch x86_64` or `--arch aarch64` overrides detection, for example when preparing
an installation for another machine. The script never executes the downloaded
binary. `sh install-palomar.sh --help` shows all options.

### Windows

Use Windows PowerShell 5.1 or PowerShell 7. The default destination is
`$env:LOCALAPPDATA\palomar\bin`; administrator access is not needed.

```powershell
Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/alphnology/palomar/main/scripts/install.ps1 -OutFile install-palomar.ps1
Get-Content .\install-palomar.ps1
& .\install-palomar.ps1
$env:Path = "$env:LOCALAPPDATA\palomar\bin;$env:Path"
palomar --version
```

Your execution policy must permit the reviewed script to run. The README also
shows a direct in-memory invocation. To pin a release or change the destination:

```powershell
& .\install-palomar.ps1 -Version X.Y.Z -InstallDir "$env:USERPROFILE\bin"
```

`-Architecture x86_64` or `-Architecture aarch64` overrides native OS detection.
Close a running executable before replacing it if Windows reports it is in use.

### PATH, upgrades and removal

The printed PATH command applies to the current session. Add the directory to your
shell profile on macOS/Linux, or your **user Path** in Windows Environment Variables,
for future terminals. When changing the destination, use that directory in PATH.
Avoid installing a second copy ahead of an existing Homebrew installation; use
`brew upgrade palomar` to update a copy managed by Homebrew.

Remove the installed executable to uninstall, and remove the PATH entry if added.
Scripts install only the binary; release archives retain any extra documentation
and completions. Latest-version discovery needs GitHub access (the Windows script
uses the public GitHub API and may encounter its rate limit; specify `-Version` to
skip discovery). Checksums detect corruption; they are published by the same release
source as the archives.

New tagged releases also attach `install.sh` and `install.ps1`, so you can download
an installer from a specific release instead of the moving `main` branch. Older
releases are not backfilled automatically.
