#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
sdk=${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK directory}
ndk_version=${ANDROID_NDK_VERSION:-28.0.13004108}
ndk="$sdk/ndk/$ndk_version"
llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
api=29
build="$root/android/build/ci"
native="$root/android/build/native"
assets="$root/android/build/assets"
jobs=$(nproc)

if [[ ! -x "$llvm/clang" ]]; then
    echo "Missing Linux x86_64 NDK $ndk_version at $ndk" >&2
    exit 1
fi

openssl_version=3.5.10
libssh2_version=1.11.1
curl_version=8.23.0
ca_date=2026-11-05
mkdir -p "$build/downloads" "$assets/licenses"

fetch() {
    curl --fail --silent --show-error --location --retry 3 --proto '=https' --proto-redir '=https' \
        "$1" --output "$2"
}

archive() {
    local url=$1 file="$build/downloads/$2" checksum=$3
    if ! printf '%s  %s\n' "$checksum" "$file" | sha256sum --check --status 2>/dev/null; then
        fetch "$url" "$file"
    fi
    printf '%s  %s\n' "$checksum" "$file" | sha256sum --check
}

openssl_archive="openssl-$openssl_version.tar.gz"
libssh2_archive="libssh2-$libssh2_version.tar.gz"
curl_archive="curl-$curl_version.tar.xz"
archive "https://github.com/openssl/openssl/releases/download/openssl-$openssl_version/$openssl_archive" \
    "$openssl_archive" 809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
archive "https://www.libssh2.org/download/$libssh2_archive" \
    "$libssh2_archive" d9ec76cbe34db98eec3539fe2c899d26b0c837cb3eb466a56b0f109cabf658f7
archive "https://curl.se/download/$curl_archive" \
    "$curl_archive" 8dadd7d2536a314f982ad05a651b713f426bf7d02cc2c76cffb9796f2218e6c5

ca_url="https://curl.se/ca/cacert-$ca_date.pem"
fetch "$ca_url.sha256" "$build/downloads/ca.sha256"
ca_checksum=$(awk 'NR == 1 { print $1 }' "$build/downloads/ca.sha256")
[[ "$ca_checksum" =~ ^[a-fA-F0-9]{64}$ ]]
fetch "$ca_url" "$build/downloads/ca-bundle.pem"
printf '%s  %s\n' "$ca_checksum" "$build/downloads/ca-bundle.pem" | sha256sum --check
cp "$build/downloads/ca-bundle.pem" "$assets/ca-bundle.pem"

tar -xf "$build/downloads/$libssh2_archive" -C "$build"
tar -xf "$build/downloads/$curl_archive" -C "$build"
cp "$build/libssh2-$libssh2_version/COPYING" "$assets/licenses/libssh2.txt"
cp "$build/curl-$curl_version/COPYING" "$assets/licenses/curl.txt"

cd "$root"
for abi in arm64-v8a x86_64; do
    case "$abi" in
        arm64-v8a) target=aarch64-linux-android; ssl_target=android-arm64 ;;
        x86_64) target=x86_64-linux-android; ssl_target=android-x86_64 ;;
    esac

    work="$build/$abi"
    prefix="$work/openssl"
    dest="$native/$abi"
    mkdir -p "$work/openssl-source" "$dest"
    tar -xf "$build/downloads/$openssl_archive" --strip-components=1 -C "$work/openssl-source"
    (
        cd "$work/openssl-source"
        export ANDROID_NDK_ROOT="$ndk" PATH="$llvm:$PATH"
        ./Configure "$ssl_target" "-D__ANDROID_API__=$api" --prefix="$prefix" --libdir=lib \
            no-shared no-tests no-apps no-legacy -fPIC
        make -j"$jobs"
        make install_sw
    )
    cp "$work/openssl-source/LICENSE.txt" "$assets/licenses/openssl.txt"

    cmake_args=(
        -G Ninja
        "-DCMAKE_TOOLCHAIN_FILE=$ndk/build/cmake/android.toolchain.cmake"
        "-DANDROID_ABI=$abi" "-DANDROID_PLATFORM=android-$api" -DANDROID_STL=none
        -DCMAKE_BUILD_TYPE=Release
        '-DCMAKE_SHARED_LINKER_FLAGS=-Wl,-z,max-page-size=16384 -Wl,--exclude-libs,ALL'
        -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=ON -DBUILD_STATIC_LIBS=OFF -DBUILD_TESTING=OFF
        -DOPENSSL_USE_STATIC_LIBS=TRUE "-DOPENSSL_ROOT_DIR=$prefix" "-DOPENSSL_INCLUDE_DIR=$prefix/include"
        "-DOPENSSL_SSL_LIBRARY=$prefix/lib/libssl.a" "-DOPENSSL_CRYPTO_LIBRARY=$prefix/lib/libcrypto.a"
    )
    cmake -S "$build/libssh2-$libssh2_version" -B "$work/libssh2-build" "${cmake_args[@]}" \
        "-DCMAKE_INSTALL_PREFIX=$work/libssh2" -DCRYPTO_BACKEND=OpenSSL \
        -DENABLE_ZLIB_COMPRESSION=OFF -DBUILD_EXAMPLES=OFF
    cmake --build "$work/libssh2-build" --parallel "$jobs"
    cmake --install "$work/libssh2-build"

    cmake -S "$build/curl-$curl_version" -B "$work/curl-build" "${cmake_args[@]}" \
        "-DCMAKE_INSTALL_PREFIX=$work/curl" -DCURL_USE_OPENSSL=ON -DCURL_USE_LIBSSH2=OFF \
        -DCURL_USE_LIBPSL=OFF -DUSE_LIBIDN2=OFF -DUSE_NGHTTP2=OFF -DCURL_ZLIB=OFF \
        -DCURL_BROTLI=OFF -DCURL_ZSTD=OFF -DCURL_DISABLE_LDAP=ON -DCURL_DISABLE_LDAPS=ON \
        -DCURL_DISABLE_FTP=OFF -DCURL_CA_BUNDLE=none -DCURL_CA_PATH=none \
        -DBUILD_CURL_EXE=OFF -DBUILD_LIBCURL_DOCS=OFF -DBUILD_MISC_DOCS=OFF -DENABLE_CURL_MANUAL=OFF
    cmake --build "$work/curl-build" --parallel "$jobs"
    cmake --install "$work/curl-build"

    linker_var="CARGO_TARGET_${target^^}_LINKER"
    linker_var=${linker_var//-/_}
    env "$linker_var=$llvm/$target$api-clang" cargo rustc --locked --release -p ssh-build-android \
        --target "$target" --target-dir "$build/rust-target" -- -C link-arg=-Wl,-z,max-page-size=16384

    cp -L "$work/libssh2/lib/libssh2.so" "$dest/libssh2.so"
    cp -L "$work/curl/lib/libcurl.so" "$dest/libcurl.so"
    cp "$build/rust-target/$target/release/libssh_build_android.so" "$dest/libssh_build_android.so"
done
