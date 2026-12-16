#!/bin/sh
# Builds the Linux ludora binary on the BC-250 (podman, image localhost/vitrina-builder-rel with Rust)
# and installs it as ~/ludora/ludora there (data in ~/ludora/ludora-data). Run from the PC (Git Bash).
#   sh scripts/build_linux_bc250.sh
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TMP="${TMPDIR:-/tmp}/ludora-src.tgz"
(cd "$ROOT/source" && tar --exclude=./target -czf "$TMP" .)
scp -q "$TMP" pc2:/tmp/ludora-src.tgz
ssh pc2 'set -e; B=$HOME/ludora-build; mkdir -p $B/src $B/cargo-home $B/target; rm -rf $B/src/src; tar -xzf /tmp/ludora-src.tgz -C $B/src
  # a systemd user unit: an ssh session takes its processes with it
  systemd-run --user --collect --quiet --wait --unit=ludora-build-$(date +%s) sh -c "podman run --rm -v $B/src:/src:Z -v $B/cargo-home:/cargo-home:Z -v $B/target:/target:Z -e CARGO_HOME=/cargo-home -e CARGO_TARGET_DIR=/target -w /src localhost/vitrina-builder-rel cargo build --release -j 6 --bin ludora > $B/build.log 2>&1"
  tail -2 $B/build.log
  mkdir -p $HOME/ludora && cp $B/target/release/ludora $HOME/ludora/ludora.new && mv -f $HOME/ludora/ludora.new $HOME/ludora/ludora &&  # rename: a running watcher keeps the old file busy
  $HOME/ludora/ludora --version'
