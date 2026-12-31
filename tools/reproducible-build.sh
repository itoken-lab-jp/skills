# exe を誰が作っても同じバイトにするための設定。tools/*/build-all.sh と tools/check-rebuild.sh が読み込む（source）。
# - 依存のソースの場所（CARGO_HOME の下）が exe に入るので、/cargo に置き換える。手元とクラウドと CI で場所が違っても同じになる。
# - Windows の exe に作った日時を入れない（入れると PE の TimeDateStamp と CheckSum が毎回変わる）。
# - C のコード（db-read の aws-lc-sys・ring）に、コンパイラーの版の文字（.comment の "GCC: (Ubuntu 13.3.0-6ubuntu2~24.04.2)"）を入れない。
#   Ubuntu の gcc のパッチの版が1つ違うだけで exe のバイトが変わった（2026-12-31、クラウドと CI の比較）。
# - Rust の版は各 tools/<名前>/rust-toolchain.toml で固定する。Windows のリンカーは Ubuntu 24.04 の mingw-w64（GCC 13）で確かめた。
# Mac の exe は、zig（excel-read）が作るたびに違う UUID を入れるので、同じバイトにはならない（2026-12-31 に確認）。
# CARGO_HOME のパスに空白があると効かない（RUSTFLAGS は空白で区切られる）。
# RUSTFLAGS・CARGO_ENCODED_RUSTFLAGS があると、cargo は下の target ごとの設定を使わず、黙って一致しない exe ができる。だから止める
if [ -n "${RUSTFLAGS:-}${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
  echo "RUSTFLAGS か CARGO_ENCODED_RUSTFLAGS があると、同じバイトで作れない。外してから走らせる。" >&2
  exit 1
fi
cargo_home=$(cd "${CARGO_HOME:-$HOME/.cargo}" && pwd)
remap="--remap-path-prefix=$cargo_home=/cargo"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="$remap"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="$remap -C link-arg=-Wl,--no-insert-timestamp"
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="$remap"
export CFLAGS_x86_64_unknown_linux_musl="-fno-ident"
export CFLAGS_x86_64_pc_windows_gnu="-fno-ident"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
