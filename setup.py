#!/usr/bin/env python3
# -*- coding: utf-8 -*-

import os
import subprocess
import tomllib
from pathlib import Path
from setuptools import Extension, setup
from setuptools.command.build_ext import build_ext


class BuildRustAndCPythonExt(build_ext):
    def run(self):
        cargo_cmd = ["cargo", "build", "--release"]
        target = os.environ.get("CARGO_TARGET")
        if target:
            cargo_cmd.extend(["--target", target])

        # Forwards NODETREE_EXIG_PATH and other env vars automatically to build.rs
        subprocess.run(cargo_cmd, check=True)

        # setuptools only checks C source mtimes, so force relink when libnodetree.a
        # is newer than the compiled extension.
        staticlib = Path(
            f"target/{target}/release/libnodetree.a"
            if target
            else "target/release/libnodetree.a"
        )
        if staticlib.exists():
            lib_mtime = staticlib.stat().st_mtime
            for ext in self.extensions:
                ext_path = Path(self.get_ext_fullpath(ext.name))
                if not ext_path.exists() or lib_mtime > ext_path.stat().st_mtime:
                    self.force = True
                    break

        super().run()


if __name__ == "__main__":
    target = os.environ.get("CARGO_TARGET")
    staticlib_path = (
        f"target/{target}/release/libnodetree.a"
        if target
        else "target/release/libnodetree.a"
    )

    c_sources = [str(p) for p in Path("cpython").glob("*.c")]
    libraries = ["pthread", "dl", "m"] if os.name == "posix" else []

    manifest = Path(__file__).with_name("Cargo.toml").read_text("utf-8")

    setup(
        version=tomllib.loads(manifest)["package"]["version"],
        packages=[],
        ext_modules=[
            Extension(
                name="nodetree",
                sources=c_sources,
                include_dirs=["include"],
                extra_objects=[staticlib_path],
                libraries=libraries,
            )
        ],
        cmdclass={"build_ext": BuildRustAndCPythonExt},
    )
