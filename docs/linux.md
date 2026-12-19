# Install GeoFlow on Linux

Use an x86-64 Linux desktop with Bash, curl, coreutils and Qt 6 Quick. The release is built on Ubuntu 24.04, so it needs glibc 2.39 or newer.

On Ubuntu 24.04, install the desktop dependencies first:

```sh
sudo apt install curl libqt6widgets6 libqt6quickcontrols2-6 qt6-qpa-plugins qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtquick-controls qml6-module-qtquick-templates qml6-module-qtquick-layouts qml6-module-qtqml-workerscript
```

On Arch Linux:

```sh
sudo pacman -S --needed curl qt6-base qt6-declarative
```

## Install or update

```sh
curl -fsSL https://raw.githubusercontent.com/ryanistr/GeoFlow/main/Install.sh | bash
```

The [installer](../Install.sh) downloads the latest release, checks its SHA-256 digest and tests the app before replacing the installed binary. Run `~/.local/bin/geoflow` to open it, or `geoflow` if that folder is on your PATH. Your workspace is `~/GeoFlow`.
