#!/usr/bin/env bash
# Developed by @davdxpx
# The packer for Linux (docs/plan/linux.md), staged in a folder that packer_kit.py zips into packer-<commit>-linux-<arch>.zip:
# the importer, Python 3.14 with upstream's environment, the two modules and the Oodle worker that upstream's Linux builder would
# otherwise compile, and upstream's tools without the games' tables. Checked the way the Windows kit is checked.
#
#   linux_packer.sh <upstream checkout> <kit folder> <upstream ref> <upstream commit> <packer kit .zip>
#
# Needs gcc, g++, cmake, patch and zlib's static library (zlib1g-dev). Writes <kit folder>/tools/nximport_cli, which the
# AppImage takes too.
set -euo pipefail
UP=$(cd "$1" && pwd)
mkdir -p "$2"
KIT=$(cd "$2" && pwd)
REF=$3
SHA=$4
ZIP=$5
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# Both layouts: stage 1 moved scripts/ and .build/ out of peanuts/; the B layout moves dm/ -> engine/, games/, packer/, third_party/
# and android/environment.yml -> packer/environment.yml
if [ -f "$UP/scripts/peanuts_build.py" ]; then PB=scripts; BUILD=.build; ENVCHECK=packer_env.py
else PB=peanuts/scripts; BUILD=peanuts/.build; ENVCHECK=bananative_env.py; fi
if [ -d "$UP/packer" ]; then ENGINE=engine; PACKER=packer; TP=third_party; ENV_YML=packer/environment.yml
else ENGINE=dm; PACKER=dm/gfx/tools; TP=dm/third_party; ENV_YML=android/environment.yml; fi

echo "=== the importer"
cmake -S "$UP/$ENGINE/peanuts/import" -B "$WORK/import" -DCMAKE_BUILD_TYPE=Release -DZLIB_USE_STATIC_LIBS=ON > /dev/null
cmake --build "$WORK/import" --target nximport_cli -j"$(nproc)" > /dev/null
mkdir -p "$KIT/tools"
cp "$WORK/import/nximport_cli" "$KIT/tools/nximport_cli"
ldd "$KIT/tools/nximport_cli"
if ldd "$KIT/tools/nximport_cli" | grep -q "libz\."; then
  echo "nximport_cli links zlib dynamically; it should carry it" >&2
  exit 1
fi

echo "=== Python 3.14 and .NET (upstream's $ENV_YML)"
# a fixed micromamba, checked: a new one cannot change or break a kit by itself
MICROMAMBA=2.10.0-0
MICROMAMBA_SHA256=443d1d661dae658b6759b11202ab3f914678e4a0fff571d27c0d574182d1b520
curl -fsSL --retry 3 -o "$WORK/micromamba" "https://github.com/mamba-org/micromamba-releases/releases/download/$MICROMAMBA/micromamba-linux-64"
echo "$MICROMAMBA_SHA256  $WORK/micromamba" | sha256sum -c -
chmod +x "$WORK/micromamba"
MAMBA_ROOT_PREFIX="$WORK/mamba" "$WORK/micromamba" create -y -q -p "$KIT/env" -f "$UP/$ENV_YML"
PY="$KIT/env/bin/python3"
"$PY" --version
test -x "$KIT/env/lib/dotnet/dotnet" || { echo ".NET is not in env/lib/dotnet, where the builder and upstream look" >&2; exit 1; }

echo "=== upstream's files"
mkdir -p "$KIT/upstream"
for dir in games engine/gfx/nvn engine/host engine/peanuts/profile engine/peanuts/reuse \
           packer third_party/ryujinx/src/Ryujinx.Graphics.Shader third_party/ooz \
           dm/games dm/gfx/nvn dm/gfx/tools dm/host dm/peanuts/profile dm/peanuts/reuse \
           dm/third_party/ryujinx/src/Ryujinx.Graphics.Shader dm/third_party/ooz dm/tools \
           peanuts/scripts scripts; do
  if [ -d "$UP/$dir" ]; then
    mkdir -p "$KIT/upstream/$(dirname "$dir")"
    cp -R "$UP/$dir" "$KIT/upstream/$dir"
  fi
done
for f in dm/ios/tools/ios_metal.py VERSION release/games.tsv release/games.json release/release-titles.txt \
         peanuts/VERSION peanuts/games.tsv peanuts/games.json peanuts/release-titles.txt \
         peanuts-docs/reference/env_switches.tsv peanuts-docs/reference/env_gates_retired.tsv; do  # the epochs a kit with a baseline row is checked against
  if [ -f "$UP/$f" ]; then
    mkdir -p "$KIT/upstream/$(dirname "$f")"
    cp "$UP/$f" "$KIT/upstream/$f"
  fi
done
printf '{\n  "repo": "igawa6/peanuts-native",\n  "branch": "%s",\n  "sha": "%s"\n}\n' "$REF" "$SHA" > "$KIT/upstream/.builder_upstream.json"

# Built after the sources are in place and stored after them in the kit, so upstream's builder finds each newer than its source and
# uses it as it is: no compiler needed on the PC.
echo "=== _nxyaz0 and _nxaes for the kit's Python ($BUILD/pymod, as upstream's build_pymod makes them)"
INC=$("$PY" -c "import sysconfig; print(sysconfig.get_paths()['include'])")
EXT=$("$PY" -c "import sysconfig; print(sysconfig.get_config_var('EXT_SUFFIX'))")
PYMOD="$KIT/upstream/$BUILD/pymod"
mkdir -p "$PYMOD"
for mod in nxyaz0 nxaes; do
  gcc -O2 -Wall -fPIC -shared "-ffile-prefix-map=$UP/$ENGINE/peanuts/pack_worker=$ENGINE/peanuts/pack_worker" -I "$INC" \
    -o "$PYMOD/_${mod}${EXT}" "$UP/$ENGINE/peanuts/pack_worker/${mod}.c"
done

echo "=== the packer's slow parts in C (native/)"
bash "$(dirname "$0")/native_passes.sh" "$KIT"

echo "=== the Oodle worker ($BUILD/ooz/unoodle; its GPL source is in upstream/$TP/ooz)"
sh "$UP/$TP/ooz/build.sh" "$KIT/upstream/$BUILD/ooz/unoodle" g++ -static-libstdc++ -static-libgcc

echo "=== what the packer never runs leaves the environment (the checks below run without it)"
# headers (the two modules are built above), pip, the terminal database with its link in lib, and libpython's shared copy when python3.14 carries it
rm -rf "$KIT/env/include" "$KIT/env/share/terminfo" "$KIT/env/lib/terminfo" "$KIT"/env/lib/python3.*/site-packages/pip "$KIT"/env/lib/python3.*/site-packages/pip-*
if ! ldd "$KIT/env/bin/python3.14" | grep -q libpython; then
  rm -f "$KIT"/env/lib/libpython3.*.so*
fi

echo "=== checks"
"$PY" "$KIT/upstream/scripts/$ENVCHECK"
"$PY" "$KIT/upstream/$PB/prepare_pc_translator.py"
"$PY" "$KIT/upstream/$PACKER/dmsh_chain.py"
"$PY" "$KIT/upstream/$PACKER/vk_android_build.py" --version
PYTHONPATH="$PYMOD" "$PY" -c "import _nxyaz0, _nxaes; assert _nxyaz0.decode(b'Yaz0\x00\x00\x00\x04\x00\x00\x00\x00\x00\x00\x00\x00\xf0abcd') == b'abcd'; assert len(_nxaes.ecb_decrypt(bytes(16), bytes(16))) == 16; print('ok _nxyaz0 + _nxaes')"
# upstream's builder takes what the kit brings: no compiler is asked for (CC and CXX that cannot compile)
CC=/bin/false CXX=/bin/false "$PY" - "$KIT/upstream/$PB" <<'EOF'
import sys
sys.path.insert(0, sys.argv[1])
import peanuts_build as b
for name, (got, why) in (("unoodle", b.build_unoodle()), ("_nxyaz0", b.build_nxyaz0()), ("_nxaes", b.build_nxaes())):
    assert got is not None, f"{name}: {why}"
    print(f"ok {name}: {got}")
EOF
set +e
"$KIT/tools/nximport_cli" > /dev/null 2>&1; IMPORTER=$?
"$KIT/upstream/$BUILD/ooz/unoodle" < /dev/null > /dev/null 2>&1; OOZ=$?
set -e
for pair in "nximport_cli:$IMPORTER" "unoodle:$OOZ"; do
  case ${pair#*:} in 126|127) echo "${pair%%:*} does not start (exit ${pair#*:})" >&2; exit 1;; esac
  echo "ok ${pair%%:*} starts (exit ${pair#*:})"
done
du -sh "$KIT"
echo "=== the largest parts"
du -m -d 3 "$KIT/env" | sort -n | tail -15

echo "=== the kit, zipped, and unpacked again as the builder does: the packer finds every module it imports"
python3 "$(dirname "$0")/packer_kit.py" "$KIT" "$ZIP"
mkdir -p "$WORK/unpacked"
unzip -q "$ZIP" -d "$WORK/unpacked"
# as build-windows checks the Windows kit: every module the packer imports at its start must be in the kit
for script in $PB/peanuts_build.py scripts/pack_android.py; do
  "$WORK/unpacked/env/bin/python3" "$WORK/unpacked/upstream/$script" --help > /dev/null
  echo "ok $script starts from the zipped kit"
done
