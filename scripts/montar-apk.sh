#!/usr/bin/env bash
# Monta o APK do Larin sem Gradle e sem dex: aapt2, biblioteca Rust,
# libc++_shared.so do Skia, zipalign de página de 16 KB e apksigner.
# Uso: montar-apk.sh <liblarin.so> <arm64-v8a|x86_64> <saida.apk>
set -euo pipefail
SO=$1; ABI=$2; OUT=$3
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
SDK="${SDK:-${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/workspace/tools/android-sdk}}}"
NDK="${NDK:-${ANDROID_NDK_HOME:-$HOME/workspace/tools/android-ndk}}"
JDK="${JDK:-${JAVA_HOME:-$HOME/workspace/tools/jdk21}}"
export JAVA_HOME="$JDK"; export PATH="$JDK/bin:$PATH"
BT="$SDK/build-tools/34.0.0"
ZA="$SDK/build-tools/36.0.0/zipalign"
SIGN="$SDK/build-tools/36.0.0/apksigner"
PLATFORM="$SDK/platforms/android-34"
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
"$BT/aapt2" compile --dir "$RAIZ/android/res" -o "$W/res.zip"
"$BT/aapt2" link -o "$W/unsigned.apk" -I "$PLATFORM/android.jar" \
  --manifest "$RAIZ/android/AndroidManifest.xml" "$W/res.zip"
mkdir -p "$W/stage/lib/$ABI"
# O ajudante do backend Android do Slint precisa ir como classes.dex,
# sem ele o instalador recusa o APK. Nao e codigo nosso.
DEX="${DEX:-$(find "$RAIZ/target" -path "*i-slint-backend-android-activity*/out/classes.dex" -printf "%T@ %p\n" 2>/dev/null | sort -nr | head -1 | cut -d" " -f2-)}"
[ -n "$DEX" ] && [ -f "$DEX" ] || { echo "classes.dex do Slint nao encontrado" >&2; exit 1; }
cp "$DEX" "$W/stage/classes.dex"
cp "$SO" "$W/stage/lib/$ABI/liblarin.so"
# O Skia pré-compilado do Slint referencia o libc++ do NDK; sem
# empacotar o libc++_shared.so o dlopen falha ao abrir.
case "$ABI" in
  arm64-v8a) TRIPLE=aarch64-linux-android ;;
  x86_64) TRIPLE=x86_64-linux-android ;;
  *) echo "ABI desconhecida: $ABI" >&2; exit 1 ;;
esac
cp "$NDK/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/$TRIPLE/libc++_shared.so" \
  "$W/stage/lib/$ABI/"
(cd "$W/stage" && zip -q -0 -r "$W/unsigned.apk" lib classes.dex)
"$ZA" -f -P 16 4 "$W/unsigned.apk" "$W/aligned.apk"
KS="${KEYSTORE:-$HOME/.larin-test.jks}"
KSPASS="${KEYSTORE_PASS:-android}"
if [ ! -f "$KS" ]; then
  keytool -genkeypair -keystore "$KS" -storepass "$KSPASS" -keypass "$KSPASS" \
    -alias larin -keyalg RSA -keysize 2048 -validity 3650 -dname CN=Larin
fi
"$SIGN" sign --ks "$KS" --ks-pass "pass:$KSPASS" --key-pass "pass:$KSPASS" \
  --out "$OUT" "$W/aligned.apk"
"$SIGN" verify "$OUT"
"$ZA" -c -P 16 4 "$OUT" && echo "zipalign pagina ok: $OUT"
