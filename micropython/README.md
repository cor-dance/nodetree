# `nodetree` for MicroPython

`nodetree` integrates with MicroPython as a `USER_C_MODULES` package. All XML/EXI parsing, DOM, and ORM logic lives in the Rust static library (`libnodetree.a`), while `nodetree_mpy.c` provides the MicroPython runtime bindings against `include/nodetree_ffi.h`.

## Files

- `nodetree_mpy.c` — MicroPython user C module (`MP_REGISTER_MODULE(MP_QSTR_nodetree, ...)`).
- `micropython.mk` — Make build fragment for Make-based ports (`unix`, `stm32`, etc.).
- `micropython.cmake` — CMake build fragment for CMake-based ports (`esp32`, `rp2`, etc.).

## Import behavior & `MICROPY_MODULE_BUILTIN_SUBPACKAGES`

- **Effect of `MICROPY_MODULE_BUILTIN_SUBPACKAGES=0`:**
  - MicroPython's `ports/unix` `standard` variant builds with `MICROPY_CONFIG_ROM_LEVEL_EXTRA_FEATURES`, which leaves `MICROPY_MODULE_BUILTIN_SUBPACKAGES` at `0` (only `EVERYTHING` enables `1` by default).
  - When `MICROPY_MODULE_BUILTIN_SUBPACKAGES=0`, `import nodetree.orm` (or `import nodetree.dom`, `import nodetree.sax`) raises `ImportError: no module named 'nodetree.orm'` because MicroPython's `import a.b` does not look inside built-in C module `a` for subpackages.
  - `from nodetree import orm` and `import nodetree; nodetree.orm` work regardless. To allow `import nodetree.orm`, build MicroPython with `MICROPY_MODULE_BUILTIN_SUBPACKAGES=1` in `mpconfigport.h` / `mpconfigvariant.h`.
- **Dynamic `__getattr__` on submodules:**
  - `sax`, `dom`, and `orm` resolve their types dynamically from `nodetree_root_module()` via `__getattr__`. Because their globals tables are ROM dicts, `dir(orm)` only lists the static ROM keys (`__name__`, `__getattr__`), even though `orm.Document`, `orm.Element`, `orm.Comment`, and `orm.ProcessingInstruction` are all available.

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
./target/micropython-src/ports/unix/build-standard/micropython -c "from nodetree import orm; print(orm.Document('<root/>'))"
```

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
