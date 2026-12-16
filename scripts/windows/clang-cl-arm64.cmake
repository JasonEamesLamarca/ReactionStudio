# CMake toolchain for C/C++ dependencies built for aarch64-pc-windows-msvc (ADR-0007).
# whisper.cpp's ggml refuses MSVC on ARM ("MSVC is not supported for ARM, use clang"), so the
# ARM64 build uses clang-cl from LLVM, producing MSVC-compatible ARM64 objects.
# Used through CMAKE_TOOLCHAIN_FILE_aarch64_pc_windows_msvc + CMAKE_GENERATOR_aarch64_pc_windows_msvc=Ninja
# (see scripts/windows/env.ps1); x64 builds keep MSVC.
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR ARM64)
set(CMAKE_C_COMPILER clang-cl)
set(CMAKE_CXX_COMPILER clang-cl)
set(CMAKE_C_COMPILER_TARGET arm64-pc-windows-msvc)
set(CMAKE_CXX_COMPILER_TARGET arm64-pc-windows-msvc)
# the compiler checks only compile; linking happens in rustc with the MSVC linker
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
# The cmake crate passes its own CMAKE_CXX_FLAGS, which drops CMake's MSVC default /EHsc;
# whisper.cpp uses C++ exceptions.
string(APPEND CMAKE_CXX_FLAGS " /EHsc")
# The Rust side links the C runtime statically (.cargo/config.toml, +crt-static). whisper.cpp asks
# for CMake 3.5, which leaves CMP0091 OLD: CMake then puts /MD in CMAKE_<LANG>_FLAGS_RELEASE, after
# the cmake crate's -MT, and the link fails. NEW makes CMake take the runtime from
# CMAKE_MSVC_RUNTIME_LIBRARY instead.
set(CMAKE_POLICY_DEFAULT_CMP0091 NEW)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")
