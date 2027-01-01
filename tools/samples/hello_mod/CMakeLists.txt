cmake_minimum_required(VERSION 3.24)

project(SpindleHelloMod VERSION 0.1.0 LANGUAGES CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
  message(FATAL_ERROR "Spindle hello_mod requires a 64-bit (x64) build.")
endif()

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if(MSVC)
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
  add_compile_definitions(_CRT_SECURE_NO_WARNINGS)
endif()

get_filename_component(SPINDLE_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
set(SPINDLE_HELLO_MOD_DIST_DIR "${SPINDLE_REPO_ROOT}/dist/mods/hello_mod"
    CACHE PATH "Staging directory for hello_mod DLL and manifest")

add_library(hello_mod SHARED hello_mod.cpp)
target_include_directories(hello_mod PRIVATE
  "${SPINDLE_REPO_ROOT}/src/Spindle.Runtime/mod-api/include")
if(MSVC)
  target_compile_options(hello_mod PRIVATE /W4 /utf-8)
endif()
set_target_properties(hello_mod PROPERTIES
  OUTPUT_NAME "hello_mod"
  PREFIX ""
  SUFFIX ".dll")

add_custom_command(TARGET hello_mod POST_BUILD
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${SPINDLE_HELLO_MOD_DIST_DIR}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "$<TARGET_FILE:hello_mod>" "${SPINDLE_HELLO_MOD_DIST_DIR}/hello_mod.dll"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "${CMAKE_CURRENT_SOURCE_DIR}/spindle.mod.json" "${SPINDLE_HELLO_MOD_DIST_DIR}/spindle.mod.json"
  VERBATIM)
