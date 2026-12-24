#!/bin/sh
# The build that is given out. The compiler writes the paths of its sources into the program, for
# panic messages: here they are rewritten, so that no home directory or user name goes with it.
#
#   sh scripts/release.sh [cargo build arguments]
#
# The program is target/dist/release/my_golf_4_car. It is built apart from the usual release build,
# which these flags would otherwise make stale.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd -P)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
sysroot=$(cd "$root" && rustc --print sysroot)

# The compiler takes the last prefix that fits, so the widest comes first.
maps="$HOME=/home
$cargo_home=/cargo
$sysroot=/rust
$root=/game"

# Separated by the unit separator, as cargo takes them, so that a path with a space stays whole.
flags=${CARGO_ENCODED_RUSTFLAGS:-}
c_flags=${CFLAGS:-}
cxx_flags=${CXXFLAGS:-}
separator=$(printf '\037')
old_ifs=$IFS
IFS='
'
for map in $maps; do
    flags="${flags:+$flags$separator}--remap-path-prefix=$map"
    # And for what build scripts compile from C.
    c_flags="$c_flags -ffile-prefix-map=$map"
    cxx_flags="$cxx_flags -ffile-prefix-map=$map"
done
IFS=$old_ifs

cd "$root"
CARGO_ENCODED_RUSTFLAGS=$flags CFLAGS=$c_flags CXXFLAGS=$cxx_flags CARGO_INCREMENTAL=0 \
    cargo build --release --target-dir target/dist "$@"
