#!/usr/bin/env bash
# Developed by @davdxpx
# What makes a build on a PC fast, ready made in the packer kit's native/ folder (the builder names each file to the packer: tool_env in
# crates/build/src/build.rs). Upstream compiles these two on the computer itself and runs them in Python where there is no compiler,
# which is every player's Windows PC; the packs are the same either way.
#   libdmsh_spvn     the work on each shader after its translation (vk_android_spv_native/spvn.c)
#   libdmsh_rwspin   the search over the game's code for spin waits (rwspin_native/rwspin.c)
#   libSPIRV-Tools-shared.so   Windows only: the shader check as a library. A program start per shader is slow there. The name ends in .so
#                    because upstream takes a check with that ending as a library.
#
#   native_passes.sh <kit folder, with env/ and upstream/ in place>
set -euo pipefail
KIT=$1
mkdir -p "$KIT/native"
EXT=so
PY="$KIT/env/bin/python3"
if [ -f "$KIT/env/python.exe" ]; then
  EXT=dll
  PY="$KIT/env/python.exe"
  cp "$KIT/env/Library/bin/SPIRV-Tools-shared.dll" "$KIT/native/libSPIRV-Tools-shared.so"
fi
for lib in "spvn SPVN_SOURCE" "rwspin RWS_SOURCE"; do
  read -r name define <<< "$lib"
  src=$(find "$KIT/upstream" -path "*_native/$name.c" | head -n 1)
  if [ -z "$src" ]; then echo "no $name.c in this Peanuts Native"; continue; fi
  sha=$(sha256sum "$src" | cut -c1-64)
  # as upstream's build.sh beside the source
  gcc -shared -fPIC -O2 -std=gnu11 -fvisibility=hidden -static-libgcc -D"$define=\"$sha\"" -o "$KIT/native/libdmsh_$name.$EXT" "$src"
done
# each loads in the kit's own Python and was made from the kit's own source
"$PY" - "$KIT" <<'EOS'
import ctypes, hashlib, pathlib, sys
kit = pathlib.Path(sys.argv[1]).resolve()
for lib in sorted((kit / 'native').iterdir()):
    L = ctypes.CDLL(str(lib))
    name = lib.stem.removeprefix('libdmsh_')
    if name in ('spvn', 'rwspin'):
        source = L.spvn_source if name == 'spvn' else L.rws_source
        source.restype = ctypes.c_char_p
        src = next((kit / 'upstream').rglob(f'*_native/{name}.c'))
        assert source().decode() == hashlib.sha256(src.read_bytes()).hexdigest(), f'{lib.name} is not of {src}'
    else:
        L.spvSoftwareVersionString.restype = ctypes.c_char_p
        print(L.spvSoftwareVersionString().decode())
    print('ok', lib.name)
EOS
