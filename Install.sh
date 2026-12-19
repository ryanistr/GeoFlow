#!/usr/bin/env bash
set -euo pipefail

install_geoflow() (
    [[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Requires Linux x86-64.' >&2; exit 1; }
    local bin="$HOME/.local/bin" workspace="$HOME/GeoFlow"
    local url=https://github.com/ryanistr/GeoFlow/releases/latest/download
    local asset=geoflow-linux-x86_64 tmp
    mkdir -p "$bin" "$workspace"/{Input,Output,Tools/Logs}
    tmp=$(mktemp -d "$bin/.geoflow.XXXXXXXX")
    trap 'rm -rf -- "$tmp"' EXIT
    cd "$tmp"
    for file in "$asset" "$asset.sha256"; do
        curl -fsSL --proto '=https' "$url/$file" -o "$file"
    done
    sha256sum -c "$asset.sha256"
    chmod 755 "$asset"
    if ! QT_QPA_PLATFORM=offscreen "./$asset" --smoke-test --dir "$workspace"; then
        echo 'Check your Qt 6 runtime: https://github.com/ryanistr/GeoFlow/blob/main/docs/linux.md' >&2
        exit 1
    fi
    cat > launcher <<'EOF'
#!/usr/bin/env bash
export GEOFLOW_WORKSPACE="${GEOFLOW_WORKSPACE:-$HOME/GeoFlow}"
exec "$HOME/.local/bin/geoflow-bin" "$@"
EOF
    chmod 755 launcher
    mv -fT "$asset" "$bin/geoflow-bin"
    mv -fT launcher "$bin/geoflow"
    echo "Launch: $bin/geoflow"
)

install_geoflow
