# `nodetree` for MicroPython

`nodetree` integrates with MicroPython as a `USER_C_MODULES` package. All XML/EXI parsing and ORM logic lives in the Rust static library (`libnodetree.a`), while `nodetree_mpy.c` provides the MicroPython runtime bindings against `include/nodetree_ffi.h`.

## Files

- `nodetree_mpy.c` — MicroPython user C module (`MP_REGISTER_MODULE(MP_QSTR_nodetree, ...)`).
- `micropython.mk` — Make build fragment for Make-based ports (`unix`, `stm32`, etc.).
- `micropython.cmake` — CMake build fragment for CMake-based ports (`esp32`, `rp2`, etc.).

## Import behavior

- `nodetree` is a single module with no subpackages, so `import nodetree` works on every port and no `MICROPY_MODULE_BUILTIN_SUBPACKAGES` setting is needed.
- `Document`, `Element`, `Comment` and `ProcessingInstruction` are resolved on first access from `nodetree_root_module()` through `MP_REGISTER_MODULE_DELEGATION`. Because the module globals are a ROM dict, `dir(nodetree)` lists only the static keys (`__name__`, `version`), even though the four types are available.

## Local `ports/unix` test build (in `target/`)

Because MicroPython `USER_C_MODULES` must be compiled into the `micropython` binary, local testing unpacks MicroPython into `target/micropython-src/` and stages `nodetree` under `target/micropython-mods/nodetree/`.

*(Staging under a `nodetree/` subdirectory is intentional: pointing `USER_C_MODULES` directly at the repo root would pick up `micropython/micropython.mk`, which causes `ports/unix` to create `build-standard/micropython/` for object files and collide with the `build-standard/micropython` output binary.)*

```sh
# 1. Build the Rust static library
cargo build --release

# 2. Unpack MicroPython source (e.g. from /var/cache/distfiles)
mkdir -p target/micropython-src
tar -xf /var/cache/distfiles/micropython-1.25.0.tar.xz -C target/micropython-src --strip-components=1

# 3. Strip -Werror for newer GCC versions and build mpy-cross
sed -e 's#-Werror##g' -i target/micropython-src/ports/unix/Makefile target/micropython-src/mpy-cross/Makefile
make -j$(nproc) -C target/micropython-src/mpy-cross

# 4. Stage the self-contained module directory
mkdir -p target/micropython-mods/nodetree/include
cp micropython/nodetree_mpy.c target/micropython-mods/nodetree/
cp include/nodetree_ffi.h target/micropython-mods/nodetree/include/
cp target/release/libnodetree.a target/micropython-mods/nodetree/
cat > target/micropython-mods/nodetree/micropython.mk <<'EOF'
NODETREE_MOD_DIR := $(USERMOD_DIR)
SRC_USERMOD_C += $(NODETREE_MOD_DIR)/nodetree_mpy.c
CFLAGS_USERMOD += -I$(NODETREE_MOD_DIR)/include
LDFLAGS_USERMOD += $(NODETREE_MOD_DIR)/libnodetree.a
EOF

# 5. Build ports/unix with nodetree linked in
make -j$(nproc) -C target/micropython-src/ports/unix \
    USER_C_MODULES="$(pwd)/target/micropython-mods" STRIP=

# 6. Run
./target/micropython-src/ports/unix/build-standard/micropython -c "import nodetree; print(nodetree.Document('<root/>'))"
```

## ESP32-C6 build (`ports/esp32`, CMake)

The ESP32-C6 is RISC-V (`rv32imac`), so nodetree is built `no_std` for
`riscv32imac-unknown-none-elf`. Rust then allocates from the C heap through
`malloc`/`free` (`src/allocator.rs`) and a panic calls `abort()`. MicroPython 1.25
supports ESP-IDF v5.2 to v5.4; its CI uses v5.2.2. Everything below stays in `target/`.

`ESP32_GENERIC_C6` does not fit: its 1.94 MiB app partition is too small for
MicroPython (with BLE) plus nodetree. `boards/NODETREE_ESP32_C6` is the same board
with a 2.375 MiB app partition and a 1.56 MiB filesystem.

Rust allocations live on the C heap, which MicroPython's collector cannot see, so the
adapter runs `gc_collect()` each time nodetree's heap use grows by
`NODETREE_MPY_GC_THRESHOLD` (32 KiB). Build with `-DNODETREE_MPY_GC_STRESS` to collect
on every call into Rust while debugging.

```sh
# 1. ESP-IDF and its RISC-V toolchain (once, about 2 GB)
git clone --depth 1 --branch v5.2.2 https://github.com/espressif/esp-idf.git target/esp-idf
git -C target/esp-idf submodule update --init --recursive --depth 1
IDF_TOOLS_PATH=$PWD/target/espressif target/esp-idf/install.sh esp32c6

# 2. nodetree for the C6. The size options are optional: they bring
#    MicroPython + nodetree from about 2.1 MiB to 2.0 MiB.
cargo build --release --no-default-features --target riscv32imac-unknown-none-elf \
    --config 'profile.release.opt-level="z"' --config profile.release.lto=true \
    --config profile.release.codegen-units=1

# 3. MicroPython with nodetree (USER_C_MODULES names the .cmake file for CMake ports)
export IDF_TOOLS_PATH=$PWD/target/espressif CARGO_TARGET=riscv32imac-unknown-none-elf
. target/esp-idf/export.sh
B="BOARD_DIR=$PWD/micropython/boards/NODETREE_ESP32_C6 USER_C_MODULES=$PWD/micropython/micropython.cmake"
make -C target/micropython-src/ports/esp32 $B

# 4. Flash (erase first when the partition layout changes) and test
make -C target/micropython-src/ports/esp32 $B PORT=/dev/ttyACM0 erase deploy
python3 tests/run_micropython.py --port /dev/ttyACM0
```

`tests/run_micropython.py` runs every nodetree doctest and the tests in
`tests/test_tree.py` on a board (through `mpremote`) or on a unix build
(`--unix path/to/micropython`). It collects the doctests with CPython, so build the
CPython extension first.

## System / Portage packaging plan (Emergence)

Building MicroPython itself is out of scope for `nodetree`. For system-wide and cross-compiled builds in Emergence (e.g. an overlay `dev-lang/micropython` ebuild), `nodetree` installs a per-architecture self-contained module bundle into:

```text
/usr/share/micropython/<arch>/modules/nodetree/
├── micropython.mk
├── micropython.cmake
├── nodetree_mpy.c
├── include/
│   └── nodetree_ffi.h
└── libnodetree.a
```

- `libnodetree.a` is the pre-built Rust static library compiled for `<arch>`.
- `nodetree_mpy.c` is kept as C source so MicroPython's own build system compiles it with the target port's `mpconfigport.h`, QSTR generator, and `CFLAGS`.
- `micropython.mk` and `micropython.cmake` instruct MicroPython to compile `nodetree_mpy.c` against `include/nodetree_ffi.h` and link the pre-built `libnodetree.a`.

### `MPY_ARCHS` and `MPY_MODS` (`USE_EXPAND`)

An Emergence `dev-lang/micropython` ebuild can use `MPY_ARCHS` and `MPY_MODS` as `USE_EXPAND` variables:

- Make-based MicroPython ports expect `USER_C_MODULES` to be a **single parent directory** containing `<mod>/micropython.mk` (`$(USER_C_MODULES)/*/micropython.mk`), rather than a space-separated list of module paths.
- For each `arch` in `MPY_ARCHS`, the ebuild stages `${WORKDIR}/mods-${arch}/`, symlinks each enabled `mod` from `${ESYSROOT}/usr/share/micropython/${arch}/modules/${mod}` into `${WORKDIR}/mods-${arch}/${mod}`, and passes `USER_C_MODULES="${WORKDIR}/mods-${arch}"` (for CMake ports, it can also emit a top-level `micropython.cmake` that `include()`s each symlinked module's `micropython.cmake`).
