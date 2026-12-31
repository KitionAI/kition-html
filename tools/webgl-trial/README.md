# Drawing the three.js cube offscreen

This is a backend comparison for [issue #1](https://github.com/KitionAI/kition-html/issues/1).
The released kit still answers `null` for `getContext('webgl2')`. Only an instrumented
copy of the native executable can run this trial.

**Take ANGLE forward for the next experiment.** It ran the same pair of GLSL ES shaders on
Metal and on software Vulkan. The system route drew the cube too, with a smaller set of files
to ship on macOS. It needed a desktop shader translator, identifier mapping and a surface
framebuffer. Its Linux path still needs testing. Neither experiment settles distribution size
on all five release targets.

## What runs

1. `fixture.mjs` bundles [the original example](cube.js) with three.js r186 and esbuild. It
   checks both the bundle and the complete HTML against fixed digests. No third-party pages,
   libraries, shaders or reference pictures are checked in.
2. `prepare.mjs` unpacks the local Git HEAD into a **new** directory. It restricts the CLI
   to the embedded page at 600 × 400 with no assets, disables the kit server and turns script
   diagnostics into errors. These changes are identical in the control and both experiments.
3. The experiments add [a small JS adapter](context.js) to Boa in that copy. The original
   renderer supplies the shader sources, transforms, uniforms, vertex data and 36 indices.
   The [isolated driver](driver/src/lib.rs) compiles and links the shaders and draws one
   indexed mesh. It reverses the bottom-up RGBA rows and gives the canvas bitmap to the
   ordinary page compositor and PNG writer. No browser process is involved.
4. `measure.mjs` first checks that changing one byte of input prevents output. It runs three
   fresh CLI processes, validates the renderer and diagnostics, checks every picture, and
   compares the PNG bytes. Each backend gets a directory with its PNGs and `result.json`.
   The control must fail with the three.js context creation error and leave no PNG.

The only input is this trusted fixture. The driver owns one context on the calling thread,
accepts at most 256 calls and limits texture uploads to the one-pixel placeholders the page
uses. Unknown operations, GL errors, bad geometry and shader failures stop the trial.
It has no general WebGL object model, context isolation, resource accounting or shader
watchdog. Do not enable it for arbitrary pages or distribute the trial executable.
The ordinary kit, editor and workspace lint settings are unchanged.

## Reproduce

Use the [normal Rust, Node 24 and font setup](../../docs/development.md). Run from the
repository root. The examples use a POSIX shell. Set `KITION_RESOURCES_DIR` to the absolute
path to the resources checkout since the builds run in temporary directories.

```sh
trial=tools/webgl-trial
work=$(mktemp -d)
npm install --prefix "$work/npm" --ignore-scripts --no-save three@0.186.0 esbuild@0.25.12
node "$trial/verify.mjs" --self-test

build_cube() {
  node "$trial/prepare.mjs" "$1" "$work/npm" "$work/$1" || return 1
  (cd "$work/$1/kit" && export CARGO_TARGET_DIR="$work/$1/target" &&
    time cargo build --release -p kition-html -j 5)
}
build_cube control
node "$trial/measure.mjs" control "$work/control"
```

### A. ANGLE using Metal or SwiftShader

Use a **trusted** ANGLE distribution. Set `ANGLE_LIB` at build time to the absolute path to
`libEGL.dylib` on macOS or `libEGL.so` on Linux, beside the matching GLES library. For
software rendering also provide the matching SwiftShader Vulkan driver and ICD descriptor.
The runs below used the driver files from Chrome for Testing headless shell 147.0.7727.15.
Only the shared libraries are loaded. The filenames and availability vary by distribution.

```sh
export ANGLE_LIB=/absolute/path/to/libEGL.dylib
build_cube angle
node "$trial/measure.mjs" metal "$work/angle"  # macOS with Metal access
export VK_ICD_FILENAMES="$(dirname "$ANGLE_LIB")/vk_swiftshader_icd.json"
node "$trial/measure.mjs" swiftshader "$work/angle"
```

### B. System OpenGL with surfman and mozangle

Use macOS with access to an OpenGL 4.1 context, a C++ compiler and libclang.
The translator targets GLSL 410 Core. Its default prefix for user symbols is mapped in
both directions for this page's uniforms and attributes. The surface owns its framebuffer.

```sh
build_cube system
node "$trial/measure.mjs" system "$work/system"
```

The standalone driver's lockfile is for checks of that crate. Each temporary CLI build
resolves its own combined `kit/Cargo.lock`. Retain that file with the results and use
`--locked` for repeat builds. Set a new output directory for each measurement.
Run `cargo clean --manifest-path "$work/angle/kit/Cargo.toml" --target-dir "$work/angle/target"`
to discard the build products, replacing `angle` with the other build names as needed.

## Measurements

### macOS arm64

Kition HTML `75bdafd`, macOS 27.3.1, Apple M5 Max, Rust 1.101.0, Node 24.22.1.
Each release build started with an empty target directory and cached dependencies, with
five Cargo jobs. Builds overlapped. The wall times are **single observations under load**.
They exclude building ANGLE from source. B includes building mozangle's translator.

| Build | Executable bytes | Extra bytes | Build seconds | Fresh process times in ms |
| --- | ---: | ---: | ---: | --- |
| Guarded control | 30,928,864 | 0 | 220.12 | Context creation refused |
| A, ANGLE Metal | 31,063,408 | 134,544 | 217.09 | 314.37, 190.95, 192.58 |
| A, ANGLE SwiftShader | Same binary | 134,544 | Same build | 197.21, 153.97, 155.98 |
| B, surfman and mozangle | 32,914,336 | 1,985,472 | 244.12 | 192.52, 182.61, 185.25 |

Sizes include the same input guard in each build. They exclude fonts and dynamic libraries.
The two macOS ANGLE libraries measured 91,952 and 6,807,536 bytes. The software driver
adds another 16,524,720 bytes plus its descriptor. B used system frameworks and libraries.
Timing starts before process launch and ends after PNG output and exit. Driver caches may
persist between samples. The control stops before drawing, so subtracting its time would
give a misleading estimate of rendering cost.

ANGLE 2.1.27278 (`0d61b30acc76`) reported OpenGL ES 3.0 on Metal and ES 3.1
on SwiftShader. B reported OpenGL 4.1 and GLSL 4.10. All nine PNGs had identical bytes.
The generated kit locks for A and B had these SHA-256 digests, respectively.

```text
766b6f92dfc88c7e42fd4575347cdc94a298b40a8afaaaf1281dc10133dfaff8
c6f30280bd419c0c5811d4bc8c2d478f052a250479559aba59ac9516b9e04f07
```

### Linux x64

I cross-compiled the same ANGLE trial to `x86_64-unknown-linux-gnu` using Rust 1.101.0
and Zig 0.14.1 as the linker driver (glibc 2.31 target). A clean release build with
three jobs took 309.37 seconds and produced a 36,330,024-byte ELF executable.

I ran the x64 executable three times through QEMU user mode 10.0.13 on Linux arm64
in a network-disabled container. The Linux ANGLE build used SwiftShader (Subzero).
Each PNG matched the macOS PNG byte for byte. The driver needed X11 client libraries
even without a display server. An earlier prototype with those libraries missing stopped
during EGL initialization. The trial now loads the companion GLES library first on Linux
so a missing dependency can be reported before initializing EGL. In a repeat run with
`libX11.so.6` deliberately omitted, the CLI named that library, exited with status 1
and left no PNG.

This verifies an x64 executable under emulation. Native x64 build times, performance on
a CI runner and Linux support for B remain open.

### Picture check

The camera is four units from the box centre. The front face is 3.5 units away.
The vertical field of view is 50 degrees, so the projected half width and half height
are both `200 × 0.5 / (3.5 × tan(25°))`, about 61.272 pixels. With no multisampling
the face covers 122 × 122 pixel centres. Its normal is (0, 0, 1). The material writes
half that vector plus one half, with no sRGB conversion.

All samples covered 14,884 pixels with zero coverage or colour failures. The centre
was RGBA (128, 128, 255, 255) and the corner was (0, 0, 0, 255). The test checks
coverage everywhere, alpha everywhere and RGB away from the edge with a tolerance
of two channel levels. Its self-test includes blank, displaced, channel-swapped,
transparent and malformed inputs. The symmetric face cannot detect a vertical flip.
A later trial should include an asymmetric textured scene.

### Decisions still needed

- Agree on ownership of the native bindings, how to isolate untrusted pages and what
  limits to enforce before exposing a driver to user code.
- Set a total distribution budget that counts the libraries, driver and notices as well as
  the executable. Verify the build chain and licences for each release platform.
- Test native Linux x64 and Windows, including failure paths on machines without a GPU.
  This trial does not cover movies, the editor, conformance or the full three.js corpus.
  A wgpu implementation would need its own mapping for WebGL state and shaders. It was
  outside this comparison.
