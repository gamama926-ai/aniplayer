cmake_minimum_required(VERSION 3.22.1)
project(aniplayer_whisper LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# Expects whisper.cpp cloned at app/src/main/cpp/whisper.cpp
# (automatically fetched by .github/workflows/android-apk.yml or git clone)
set(WHISPER_DIR "${CMAKE_CURRENT_SOURCE_DIR}/whisper.cpp")

if(NOT EXISTS "${WHISPER_DIR}/CMakeLists.txt")
    message(FATAL_ERROR "whisper.cpp not found at ${WHISPER_DIR}. Run: git clone --depth 1 https://github.com/ggerganov/whisper.cpp.git ${WHISPER_DIR}")
endif()

# Always optimize GGML/whisper even in Android Debug builds (Debug -O0 is 20x slower and blows stack)
set(CMAKE_BUILD_TYPE Release CACHE STRING "" FORCE)
set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_SERVER OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(GGML_OPENMP OFF CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)
set(GGML_CPU_KLEIDIAI OFF CACHE BOOL "" FORCE)

if(ANDROID_ABI STREQUAL "arm64-v8a")
    # ARMv8.2-A with FP16 + SDOT/UDOT dotprod (2x-2.5x faster Q5/Q8 GGML matmul on Snapdragon 845+, Tensor, Dimensity)
    add_compile_options(-march=armv8.2-a+fp16+dotprod -O3 -DNDEBUG -funroll-loops -fomit-frame-pointer)
else()
    add_compile_options(-O3 -DNDEBUG)
endif()

add_subdirectory("${WHISPER_DIR}" whisper_build)

add_library(whisper_jni SHARED whisper_jni.cpp)

target_include_directories(whisper_jni PRIVATE
    "${WHISPER_DIR}/include"
    "${WHISPER_DIR}/ggml/include"
)

find_library(log-lib log)

target_link_libraries(whisper_jni PRIVATE
    whisper
    ${log-lib}
)
