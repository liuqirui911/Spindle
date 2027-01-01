cmake_minimum_required(VERSION 3.24)

project(SpindleFsrBridgeHost VERSION 0.1.0 LANGUAGES CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
  message(FATAL_ERROR "Spindle FSR Bridge host requires a 64-bit (x64) build.")
endif()

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if(MSVC)
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
  add_compile_definitions(_CRT_SECURE_NO_WARNINGS)
endif()

get_filename_component(SPINDLE_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../.." ABSOLUTE)
set(SPINDLE_FSR_HOST_DIST_DIR "${SPINDLE_REPO_ROOT}/dist/mods/fsr_bridge"
    CACHE PATH "Staging directory for the fsr_bridge host DLL and manifest")

add_library(fsr_bridge SHARED src/fsr_bridge.cpp)
target_include_directories(fsr_bridge PRIVATE
  "${CMAKE_CURRENT_SOURCE_DIR}/include"
  "${SPINDLE_REPO_ROOT}/src/Spindle.Runtime/mod-api/include")
if(MSVC)
  target_compile_options(fsr_bridge PRIVATE /W4 /utf-8)
endif()
set_target_properties(fsr_bridge PROPERTIES
  OUTPUT_NAME "fsr_bridge"
  PREFIX ""
  SUFFIX ".dll")

add_custom_command(TARGET fsr_bridge POST_BUILD
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${SPINDLE_FSR_HOST_DIST_DIR}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "$<TARGET_FILE:fsr_bridge>" "${SPINDLE_FSR_HOST_DIST_DIR}/fsr_bridge.dll"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "${CMAKE_CURRENT_SOURCE_DIR}/spindle.mod.json" "${SPINDLE_FSR_HOST_DIST_DIR}/spindle.mod.json"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "${CMAKE_CURRENT_SOURCE_DIR}/spindle.ui.json" "${SPINDLE_FSR_HOST_DIST_DIR}/spindle.ui.json"
  VERBATIM)
