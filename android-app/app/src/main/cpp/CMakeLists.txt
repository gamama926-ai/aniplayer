cmake_minimum_required(VERSION 3.22.1)
project(aniplayer_whisper LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# Expects whisper.cpp cloned at app/src/main/cpp/whisper.cpp
# (automatically fetched by .github/workflows/release.yml or git clone)
set(WHISPER_DIR "${CMAKE_CURRENT_SOURCE_DIR}/whisper.cpp")

if(NOT EXISTS "${WHISPER_DIR}/CMakeLists.txt")
    message(FATAL_ERROR "whisper.cpp not found at ${WHISPER_DIR}. Run: git clone --depth 1 https://github.com/ggerganov/whisper.cpp.git ${WHISPER_DIR}")
endif()

# Force full Release optimizations for BOTH C and C++ even during Android assembleDebug!
# (Without overriding CMAKE_C_FLAGS_DEBUG / target_compile_options, AGP compiles ggml-cpu.c at -O0 = 50x slower!)
set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_SERVER OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(GGML_OPENMP OFF CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)

if(ANDROID_ABI STREQUAL "arm64-v8a")
    # ARM KleidiAI: runtime-dispatched ARMv8.2/ARMv9 micro-kernels (i8mm, dotprod, fp16, sme) on Pixel Tensor / Snapdragon / Dimensity
    set(GGML_CPU_KLEIDIAI ON CACHE BOOL "" FORCE)
    # llamafile tinyBLAS tiled NEON/FP16 GEMM for F16, F32 Conv1D, and fallback Q8_0/Q4_0 paths
    set(GGML_LLAMAFILE ON CACHE BOOL "" FORCE)
    set(GGML_CPU_ARM_ARCH "armv8.2-a+fp16+dotprod" CACHE STRING "" FORCE)
    # ARMv8.2-A with FP16 + SDOT/UDOT dotprod
    set(ANI_OPT_FLAGS "-O3 -DNDEBUG -march=armv8.2-a+fp16+dotprod -funroll-loops -fomit-frame-pointer")
    set(ANI_OPT_LIST -O3 -DNDEBUG -march=armv8.2-a+fp16+dotprod -funroll-loops -fomit-frame-pointer)
else()
    set(GGML_CPU_KLEIDIAI OFF CACHE BOOL "" FORCE)
    set(GGML_LLAMAFILE ON CACHE BOOL "" FORCE)
    set(ANI_OPT_FLAGS "-O3 -DNDEBUG -funroll-loops")
    set(ANI_OPT_LIST -O3 -DNDEBUG -funroll-loops)
endif()

set(CMAKE_C_FLAGS "${CMAKE_C_FLAGS} ${ANI_OPT_FLAGS}")
set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} ${ANI_OPT_FLAGS}")
set(CMAKE_C_FLAGS_DEBUG "${ANI_OPT_FLAGS}" CACHE STRING "" FORCE)
set(CMAKE_CXX_FLAGS_DEBUG "${ANI_OPT_FLAGS}" CACHE STRING "" FORCE)
set(CMAKE_C_FLAGS_RELEASE "${ANI_OPT_FLAGS}" CACHE STRING "" FORCE)
set(CMAKE_CXX_FLAGS_RELEASE "${ANI_OPT_FLAGS}" CACHE STRING "" FORCE)

add_compile_options(${ANI_OPT_LIST})

add_subdirectory("${WHISPER_DIR}" whisper_build)

# Explicitly attach optimization flags to every ggml/whisper target so subproject overrides cannot drop -O3
foreach(_tgt IN ITEMS ggml ggml-base ggml-cpu whisper)
    if(TARGET ${_tgt})
        target_compile_options(${_tgt} PRIVATE ${ANI_OPT_LIST})
    endif()
endforeach()

add_library(whisper_jni SHARED whisper_jni.cpp)
target_compile_options(whisper_jni PRIVATE ${ANI_OPT_LIST})

target_include_directories(whisper_jni PRIVATE
    "${WHISPER_DIR}/include"
    "${WHISPER_DIR}/ggml/include"
)

find_library(log-lib log)

target_link_libraries(whisper_jni PRIVATE
    whisper
    ${log-lib}
)
